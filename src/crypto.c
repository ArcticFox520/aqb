#include "qb.h"

#include <fcntl.h>
#include <openssl/crypto.h>
#include <openssl/evp.h>
#include <openssl/rand.h>
#include <sys/stat.h>
#include <unistd.h>

#define KEY_LEN 32
#define NONCE_LEN 12
#define TAG_LEN 16
#define PBKDF2_ITERS 210000

static unsigned char g_master_key[KEY_LEN];
static int g_master_key_ok;

/* Read the master key from QB_MASTER_KEY (base64/hex, 32 bytes) or
 * QB_MASTER_KEY_FILE.  When neither is configured, a random key file is
 * created under the data directory (documented deployment default). */
static int parse_key_material(const char *text, size_t len, unsigned char out[KEY_LEN])
{
    char *tmp = xstrndup(text, len);
    char *t = str_trim(tmp);
    size_t tlen = strlen(t);
    if (tlen == KEY_LEN) {
        memcpy(out, t, KEY_LEN);
        free(tmp);
        return 1;
    }
    if (tlen == KEY_LEN * 2) {
        for (int i = 0; i < KEY_LEN; i++) {
            unsigned v;
            if (sscanf(t + i * 2, "%2x", &v) != 1) {
                free(tmp);
                return 0;
            }
            out[i] = (unsigned char)v;
        }
        free(tmp);
        return 1;
    }
    size_t dlen = 0;
    unsigned char *d = b64_decode(t, &dlen);
    if (d && dlen == KEY_LEN) {
        memcpy(out, d, KEY_LEN);
        free(d);
        free(tmp);
        return 1;
    }
    free(d);
    free(tmp);
    return 0;
}

int crypto_init(void)
{
    const char *env_key = getenv("QB_MASTER_KEY");
    const char *env_file = getenv("QB_MASTER_KEY_FILE");
    if (env_key && *env_key) {
        if (!parse_key_material(env_key, strlen(env_key), g_master_key))
            die("QB_MASTER_KEY must be 32 raw bytes, 64 hex chars or base64");
        g_master_key_ok = 1;
        log_info("api key encryption key loaded from QB_MASTER_KEY");
        return 0;
    }
    char *path = NULL;
    if (env_file && *env_file) {
        path = xstrdup(env_file);
    } else {
        path = path_join(g_cfg.data_dir, "master.key");
    }
    char *content = NULL;
    size_t clen = 0;
    if (file_read(path, &content, &clen, 4096) == 0) {
        if (!parse_key_material(content, clen, g_master_key))
            die("invalid master key file: %s", path);
        free(content);
        g_master_key_ok = 1;
        log_info("api key encryption key loaded from %s", path);
        free(path);
        return 0;
    }
    if (env_file && *env_file)
        die("QB_MASTER_KEY_FILE not readable: %s", path);
    unsigned char raw[KEY_LEN];
    if (rand_bytes(raw, KEY_LEN) != 0)
        die("cannot generate master key");
    char *b64 = b64_encode(raw, KEY_LEN);
    int rc = file_write_atomic(path, b64, strlen(b64));
    free(b64);
    if (rc != 0)
        die("cannot write master key file %s", path);
    chmod(path, 0600);
    memcpy(g_master_key, raw, KEY_LEN);
    g_master_key_ok = 1;
    log_warn("generated new master key at %s - back it up! losing it makes stored API keys unrecoverable", path);
    free(path);
    return 0;
}

char *crypto_encrypt(const char *plain)
{
    if (!g_master_key_ok)
        die("crypto not initialized");
    if (!plain)
        return NULL;
    size_t plen = strlen(plain);
    unsigned char nonce[NONCE_LEN];
    if (RAND_bytes(nonce, NONCE_LEN) != 1)
        return NULL;
    unsigned char *out = xmalloc(plen + TAG_LEN + 8);
    EVP_CIPHER_CTX *ctx = EVP_CIPHER_CTX_new();
    int len = 0, total = 0;
    static const unsigned char aad[] = "qbank:aikey:v1";
    if (!ctx)
        goto fail;
    if (EVP_EncryptInit_ex(ctx, EVP_aes_256_gcm(), NULL, NULL, NULL) != 1)
        goto fail;
    if (EVP_CIPHER_CTX_ctrl(ctx, EVP_CTRL_GCM_SET_IVLEN, NONCE_LEN, NULL) != 1)
        goto fail;
    if (EVP_EncryptInit_ex(ctx, NULL, NULL, g_master_key, nonce) != 1)
        goto fail;
    if (EVP_EncryptUpdate(ctx, NULL, &len, aad, (int)sizeof(aad) - 1) != 1)
        goto fail;
    if (EVP_EncryptUpdate(ctx, out, &len, (const unsigned char *)plain, (int)plen) != 1)
        goto fail;
    total = len;
    if (EVP_EncryptFinal_ex(ctx, out + total, &len) != 1)
        goto fail;
    total += len;
    unsigned char tag[TAG_LEN];
    if (EVP_CIPHER_CTX_ctrl(ctx, EVP_CTRL_GCM_GET_TAG, TAG_LEN, tag) != 1)
        goto fail;
    EVP_CIPHER_CTX_free(ctx);
    unsigned char *blob = xmalloc(NONCE_LEN + (size_t)total + TAG_LEN);
    memcpy(blob, nonce, NONCE_LEN);
    memcpy(blob + NONCE_LEN, out, (size_t)total);
    memcpy(blob + NONCE_LEN + total, tag, TAG_LEN);
    char *result = b64_encode(blob, NONCE_LEN + (size_t)total + TAG_LEN);
    free(blob);
    free(out);
    return result;
fail:
    if (ctx)
        EVP_CIPHER_CTX_free(ctx);
    free(out);
    return NULL;
}

char *crypto_decrypt(const char *encoded)
{
    if (!encoded || !*encoded)
        return NULL;
    size_t blen = 0;
    unsigned char *blob = b64_decode(encoded, &blen);
    if (!blob || blen < NONCE_LEN + TAG_LEN + 1) {
        free(blob);
        return NULL;
    }
    size_t clen = blen - NONCE_LEN - TAG_LEN;
    unsigned char *plain = xmalloc(clen + 1);
    EVP_CIPHER_CTX *ctx = EVP_CIPHER_CTX_new();
    int len = 0, total = 0;
    static const unsigned char aad[] = "qbank:aikey:v1";
    char *result = NULL;
    if (!ctx)
        goto out;
    if (EVP_DecryptInit_ex(ctx, EVP_aes_256_gcm(), NULL, NULL, NULL) != 1)
        goto out;
    if (EVP_CIPHER_CTX_ctrl(ctx, EVP_CTRL_GCM_SET_IVLEN, NONCE_LEN, NULL) != 1)
        goto out;
    if (EVP_DecryptInit_ex(ctx, NULL, NULL, g_master_key, blob) != 1)
        goto out;
    if (EVP_DecryptUpdate(ctx, NULL, &len, aad, (int)sizeof(aad) - 1) != 1)
        goto out;
    if (EVP_DecryptUpdate(ctx, plain, &len, blob + NONCE_LEN, (int)clen) != 1)
        goto out;
    total = len;
    if (EVP_CIPHER_CTX_ctrl(ctx, EVP_CTRL_GCM_SET_TAG, TAG_LEN,
                            blob + NONCE_LEN + clen) != 1)
        goto out;
    if (EVP_DecryptFinal_ex(ctx, plain + total, &len) != 1)
        goto out;
    total += len;
    plain[total] = '\0';
    result = (char *)plain;
    plain = NULL;
out:
    if (ctx)
        EVP_CIPHER_CTX_free(ctx);
    free(plain);
    free(blob);
    return result;
}

/* ------------------------------------------------------------------ */
/* password hashing                                                    */
/* ------------------------------------------------------------------ */
char *auth_hash_password(const char *pw)
{
    unsigned char salt[16];
    if (rand_bytes(salt, sizeof(salt)) != 0)
        die("cannot generate salt");
    unsigned char hash[32];
    if (PKCS5_PBKDF2_HMAC(pw, (int)strlen(pw), salt, (int)sizeof(salt),
                          PBKDF2_ITERS, EVP_sha256(), (int)sizeof(hash), hash) != 1)
        die("pbkdf2 failed");
    char *s = b64_encode(salt, sizeof(salt));
    char *h = b64_encode(hash, sizeof(hash));
    char *out = xasprintf("pbkdf2$sha256$%d$%s$%s", PBKDF2_ITERS, s, h);
    free(s);
    free(h);
    return out;
}

int auth_verify_password(const char *stored, const char *pw)
{
    if (!stored || !pw)
        return 0;
    if (!str_has_prefix(stored, "pbkdf2$sha256$"))
        return 0;
    const char *p = stored + strlen("pbkdf2$sha256$");
    char *endp = NULL;
    long iters = strtol(p, &endp, 10);
    if (!endp || *endp != '$' || iters < 1000 || iters > 10000000)
        return 0;
    p = endp + 1;
    const char *d2 = strchr(p, '$');
    if (!d2)
        return 0;
    char *salt_b64 = xstrndup(p, (size_t)(d2 - p));
    size_t slen = 0;
    unsigned char *salt = b64_decode(salt_b64, &slen);
    free(salt_b64);
    if (!salt || slen == 0) {
        free(salt);
        return 0;
    }
    size_t hlen = 0;
    unsigned char *expected = b64_decode(d2 + 1, &hlen);
    if (!expected || hlen != 32) {
        free(salt);
        free(expected);
        return 0;
    }
    unsigned char hash[32];
    int rc = PKCS5_PBKDF2_HMAC(pw, (int)strlen(pw), salt, (int)slen, (int)iters,
                               EVP_sha256(), 32, hash);
    free(salt);
    int ok = (rc == 1) && CRYPTO_memcmp(hash, expected, 32) == 0;
    free(expected);
    return ok;
}
