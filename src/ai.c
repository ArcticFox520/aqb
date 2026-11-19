#include "qb.h"

#include <arpa/inet.h>
#include <ctype.h>
#include <errno.h>
#include <fcntl.h>
#include <netdb.h>
#include <netinet/in.h>
#include <openssl/err.h>
#include <openssl/ssl.h>
#include <openssl/x509v3.h>
#include <poll.h>
#include <sys/socket.h>
#include <unistd.h>

#define AI_MAX_RESPONSE (2 * 1024 * 1024)
#define AI_MAX_REDIRECTS 3
#define AI_CONNECT_TIMEOUT_MS 8000

/* ------------------------------------------------------------------ */
/* URL / SSRF helpers                                                  */
/* ------------------------------------------------------------------ */
typedef struct {
    char *host;
    int port;
    char *path; /* path + query */
} Url;

static int port_allowed(int port)
{
    char *tmp = xstrdup(g_cfg.ai_ports ? g_cfg.ai_ports : "443,8443");
    char *save = NULL;
    int ok = 0;
    for (char *tok = strtok_r(tmp, ", ", &save); tok; tok = strtok_r(NULL, ", ", &save)) {
        if (atoi(tok) == port) {
            ok = 1;
            break;
        }
    }
    free(tmp);
    return ok;
}

static int url_parse(const char *url, Url *out, char **err)
{
    memset(out, 0, sizeof(*out));
    if (!url || strncasecmp(url, "https://", 8) != 0) {
        *err = xstrdup("AI 地址必须使用 https:// 协议");
        return -1;
    }
    const char *p = url + 8;
    if (strchr(p, '@')) {
        *err = xstrdup("AI 地址不能包含用户名或密码");
        return -1;
    }
    const char *slash = strchr(p, '/');
    size_t hostlen = slash ? (size_t)(slash - p) : strlen(p);
    if (hostlen == 0 || hostlen > 255) {
        *err = xstrdup("AI 地址主机名无效");
        return -1;
    }
    char *hostport = xstrndup(p, hostlen);
    int port = 443;
    char *host = hostport;
    if (hostport[0] == '[') {
        char *close = strchr(hostport, ']');
        if (!close) {
            free(hostport);
            *err = xstrdup("IPv6 地址格式错误");
            return -1;
        }
        *close = '\0';
        host = hostport + 1;
        if (close[1] == ':') {
            int pv = atoi(close + 2);
            if (pv <= 0 || pv > 65535) {
                free(hostport);
                *err = xstrdup("端口无效");
                return -1;
            }
            port = pv;
        } else if (close[1] != '\0') {
            free(hostport);
            *err = xstrdup("AI 地址格式错误");
            return -1;
        }
        out->host = xstrdup(host);
        free(hostport);
    } else {
        char *colon = strrchr(hostport, ':');
        if (colon) {
            *colon = '\0';
            int pv = atoi(colon + 1);
            if (pv <= 0 || pv > 65535) {
                free(hostport);
                *err = xstrdup("端口无效");
                return -1;
            }
            port = pv;
        }
        out->host = xstrdup(hostport);
        free(hostport);
    }
    if (!out->host[0]) {
        free(out->host);
        free(host);
        *err = xstrdup("主机名为空");
        return -1;
    }
    for (const char *h = out->host; *h; h++) {
        if (!(isalnum((unsigned char)*h) || *h == '-' || *h == '.' || *h == ':')) {
            free(out->host);
            *err = xstrdup("主机名包含非法字符");
            return -1;
        }
    }
    if (!port_allowed(port)) {
        free(out->host);
        *err = xstrdup("该端口不在允许范围内");
        return -1;
    }
    out->port = port;
    out->path = xstrdup(slash ? slash : "/");
    return 0;
}

static int ipv4_public(uint32_t ip)
{
    unsigned char b[4];
    b[0] = (unsigned char)(ip >> 24);
    b[1] = (unsigned char)(ip >> 16);
    b[2] = (unsigned char)(ip >> 8);
    b[3] = (unsigned char)ip;
    if (g_cfg.allow_private_ai) {
        /* test-only: allow loopback/private, still deny cloud metadata */
        if (b[0] == 169 && b[1] == 254)
            return 0;
        return 1;
    }
    if (b[0] == 0 || b[0] == 10 || b[0] == 127)
        return 0;
    if (b[0] == 100 && (b[1] & 0xC0) == 64)
        return 0; /* 100.64.0.0/10 CGNAT */
    if (b[0] == 169 && b[1] == 254)
        return 0;
    if (b[0] == 172 && (b[1] & 0xF0) == 16)
        return 0;
    if (b[0] == 192 && b[1] == 168)
        return 0;
    if (b[0] == 192 && b[1] == 0 && (b[2] == 0 || b[2] == 2))
        return 0;
    if (b[0] == 198 && (b[1] == 18 || b[1] == 19))
        return 0;
    if (b[0] == 198 && b[1] == 51 && b[2] == 100)
        return 0;
    if (b[0] == 203 && b[1] == 0 && b[2] == 113)
        return 0;
    if (b[0] >= 224)
        return 0;
    return 1;
}

static int ipv6_public(const struct in6_addr *a6)
{
    static const unsigned char v4mapped[12] = {0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff};
    if (memcmp(a6->s6_addr, v4mapped, 12) == 0) {
        uint32_t v4 = (uint32_t)a6->s6_addr[12] << 24 | (uint32_t)a6->s6_addr[13] << 16 |
                      (uint32_t)a6->s6_addr[14] << 8 | a6->s6_addr[15];
        return ipv4_public(v4);
    }
    if (g_cfg.allow_private_ai)
        return 1;
    static const struct in6_addr loopback = IN6ADDR_LOOPBACK_INIT;
    static const struct in6_addr any = IN6ADDR_ANY_INIT;
    if (memcmp(a6, &loopback, sizeof(*a6)) == 0 || memcmp(a6, &any, sizeof(*a6)) == 0)
        return 0;
    if ((a6->s6_addr[0] & 0xFE) == 0xFC)
        return 0; /* fc00::/7 unique local */
    if (a6->s6_addr[0] == 0xFE && (a6->s6_addr[1] & 0xC0) == 0x80)
        return 0; /* fe80::/10 link local */
    if (a6->s6_addr[0] == 0xFF)
        return 0; /* multicast */
    if (a6->s6_addr[0] == 0x20 && a6->s6_addr[1] == 0x01 && a6->s6_addr[2] == 0x0D &&
        a6->s6_addr[3] == 0xB8)
        return 0; /* 2001:db8::/32 documentation */
    /* 64:ff9b::/96 NAT64 and other transition prefixes are rejected below via
     * the strict global-unicast check. */
    if (a6->s6_addr[0] < 0x20 || a6->s6_addr[0] > 0x3f)
        return 0; /* only 2000::/3 global unicast is allowed */
    return 1;
}

int client_ip_is_public(const char *ip)
{
    if (!ip)
        return 0;
    struct in_addr a4;
    if (inet_pton(AF_INET, ip, &a4) == 1)
        return ipv4_public(ntohl(a4.s_addr));
    struct in6_addr a6;
    if (inet_pton(AF_INET6, ip, &a6) == 1)
        return ipv6_public(&a6);
    return 0;
}

static int sockaddr_public(const struct sockaddr *sa)
{
    char buf[INET6_ADDRSTRLEN];
    if (sa->sa_family == AF_INET) {
        const struct sockaddr_in *s4 = (const struct sockaddr_in *)sa;
        inet_ntop(AF_INET, &s4->sin_addr, buf, sizeof(buf));
        return ipv4_public(ntohl(s4->sin_addr.s_addr));
    }
    if (sa->sa_family == AF_INET6) {
        const struct sockaddr_in6 *s6 = (const struct sockaddr_in6 *)sa;
        inet_ntop(AF_INET6, &s6->sin6_addr, buf, sizeof(buf));
        return ipv6_public(&s6->sin6_addr);
    }
    return 0;
}

/* ------------------------------------------------------------------ */
/* minimal HTTPS client (TLS via OpenSSL, no redirects to private nets) */
/* ------------------------------------------------------------------ */
static SSL_CTX *tls_ctx_new(char **err)
{
    SSL_CTX *ctx = SSL_CTX_new(TLS_client_method());
    if (!ctx) {
        *err = xstrdup("无法初始化 TLS");
        return NULL;
    }
    SSL_CTX_set_min_proto_version(ctx, TLS1_2_VERSION);
    SSL_CTX_set_verify(ctx, SSL_VERIFY_PEER, NULL);
    SSL_CTX_set_default_verify_paths(ctx);
    {
        const char *ca = getenv("QB_CA_FILE");
        if (ca && *ca && SSL_CTX_load_verify_locations(ctx, ca, NULL) != 1) {
            SSL_CTX_free(ctx);
            *err = xstrdup("无法加载 QB_CA_FILE 指定的 CA 证书");
            return NULL;
        }
    }
    return ctx;
}

static int connect_with_timeout(const struct sockaddr *sa, socklen_t slen, int timeout_ms,
                                char **err)
{
    int fd = socket(sa->sa_family, SOCK_STREAM | SOCK_CLOEXEC, 0);
    if (fd < 0) {
        *err = xstrdup("无法创建网络连接");
        return -1;
    }
    int flags = fcntl(fd, F_GETFL, 0);
    fcntl(fd, F_SETFL, flags | O_NONBLOCK);
    int rc = connect(fd, sa, slen);
    if (rc != 0 && errno != EINPROGRESS) {
        close(fd);
        *err = xstrdup("连接 AI 服务失败");
        return -1;
    }
    if (rc != 0) {
        struct pollfd pfd = {.fd = fd, .events = POLLOUT};
        rc = poll(&pfd, 1, timeout_ms);
        if (rc <= 0) {
            close(fd);
            *err = xstrdup("连接 AI 服务超时");
            return -1;
        }
        int soerr = 0;
        socklen_t sl = sizeof(soerr);
        if (getsockopt(fd, SOL_SOCKET, SO_ERROR, &soerr, &sl) != 0 || soerr != 0) {
            close(fd);
            *err = xstrdup("连接 AI 服务失败");
            return -1;
        }
    }
    fcntl(fd, F_SETFL, flags);
    struct timeval tv = {.tv_sec = 20, .tv_usec = 0};
    setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
    setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv));
    return fd;
}

typedef struct {
    SSL *ssl;
    int fd;
    long long deadline;
} Net;

static int net_write(Net *n, const char *data, size_t len)
{
    size_t off = 0;
    while (off < len) {
        int w = SSL_write(n->ssl, data + off, (int)(len - off));
        if (w <= 0) {
            int e = SSL_get_error(n->ssl, w);
            if (e == SSL_ERROR_WANT_READ || e == SSL_ERROR_WANT_WRITE)
                continue;
            return -1;
        }
        off += (size_t)w;
    }
    return 0;
}

static int net_read(Net *n, char *buf, size_t cap)
{
    if (now_ms() > n->deadline)
        return -1;
    int r = SSL_read(n->ssl, buf, (int)cap);
    if (r > 0)
        return r;
    int e = SSL_get_error(n->ssl, r);
    if (e == SSL_ERROR_ZERO_RETURN)
        return 0;
    if (e == SSL_ERROR_WANT_READ || e == SSL_ERROR_WANT_WRITE) {
        if (now_ms() > n->deadline)
            return -1;
        return net_read(n, buf, cap);
    }
    return -1;
}

static char *lower_dup(const char *s)
{
    char *r = xstrdup(s ? s : "");
    for (char *p = r; *p; p++)
        *p = (char)tolower((unsigned char)*p);
    return r;
}

/* Perform a single HTTPS request; returns 0 on transport success. */
static int https_once(const char *method, const Url *u, const char *body, size_t body_len,
                      const char *api_key, char **out_body, size_t *out_len, int *out_status,
                      char **err)
{
    *out_body = NULL;
    *out_len = 0;
    *out_status = 0;
    char portbuf[8];
    snprintf(portbuf, sizeof(portbuf), "%d", u->port);
    struct addrinfo hints;
    memset(&hints, 0, sizeof(hints));
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    struct addrinfo *res = NULL;
    int gai = getaddrinfo(u->host, portbuf, &hints, &res);
    if (gai != 0 || !res) {
        *err = xstrdup("无法解析 AI 服务地址");
        return -1;
    }
    int fd = -1;
    char *connect_err = NULL;
    for (struct addrinfo *ai = res; ai; ai = ai->ai_next) {
        if (!sockaddr_public(ai->ai_addr))
            continue;
        fd = connect_with_timeout(ai->ai_addr, ai->ai_addrlen, AI_CONNECT_TIMEOUT_MS, &connect_err);
        if (fd >= 0)
            break;
    }
    freeaddrinfo(res);
    if (fd < 0) {
        *err = connect_err ? connect_err
                           : xstrdup("AI 地址指向内网或不可达目标，已阻止访问");
        return -1;
    }
    /* re-check the actual peer address (defends against DNS rebinding) */
    struct sockaddr_storage peer;
    socklen_t plen = sizeof(peer);
    if (getpeername(fd, (struct sockaddr *)&peer, &plen) != 0 || !sockaddr_public((struct sockaddr *)&peer)) {
        close(fd);
        free(connect_err);
        *err = xstrdup("AI 地址指向内网目标，已阻止访问");
        return -1;
    }

    SSL_CTX *ctx = tls_ctx_new(err);
    if (!ctx) {
        close(fd);
        free(connect_err);
        return -1;
    }
    SSL *ssl = SSL_new(ctx);
    if (!ssl) {
        SSL_CTX_free(ctx);
        close(fd);
        free(connect_err);
        *err = xstrdup("无法建立 TLS 会话");
        return -1;
    }
    SSL_set_fd(ssl, fd);
    SSL_set_tlsext_host_name(ssl, u->host);
    X509_VERIFY_PARAM *param = SSL_get0_param(ssl);
    X509_VERIFY_PARAM_set_hostflags(param, X509_CHECK_FLAG_NO_PARTIAL_WILDCARDS);
    if (X509_VERIFY_PARAM_set1_host(param, u->host, 0) != 1) {
        *err = xstrdup("证书校验设置失败");
        goto fail;
    }
    int hs = SSL_connect(ssl);
    if (hs != 1) {
        long vr = SSL_get_verify_result(ssl);
        *err = xstrdup(vr != X509_V_OK ? "AI 服务证书校验失败" : "TLS 握手失败");
        goto fail;
    }
    {
        Net net = {.ssl = ssl, .fd = fd, .deadline = now_ms() + (long long)g_cfg.ai_timeout * 1000};
        Sb req;
        sb_init(&req);
        sb_appendf(&req, "%s %s HTTP/1.1\r\n", method, u->path);
        if (u->port == 443)
            sb_appendf(&req, "Host: %s\r\n", u->host);
        else
            sb_appendf(&req, "Host: %s:%d\r\n", u->host, u->port);
        sb_append(&req, "User-Agent: qbank/" QB_VERSION "\r\n");
        sb_append(&req, "Accept: application/json\r\n");
        sb_append(&req, "Content-Type: application/json\r\n");
        if (api_key && *api_key) {
            sb_append(&req, "Authorization: Bearer ");
            sb_append(&req, api_key);
            sb_append(&req, "\r\n");
        }
        sb_appendf(&req, "Content-Length: %zu\r\n", body_len);
        sb_append(&req, "Connection: close\r\n\r\n");
        if (body && body_len)
            sb_appendn(&req, body, body_len);
        int wrc = net_write(&net, req.p, req.len);
        sb_free(&req);
        if (wrc != 0) {
            *err = xstrdup("向 AI 服务发送请求失败");
            goto fail;
        }
        /* read response */
        Sb raw;
        sb_init(&raw);
        char buf[16384];
        int n;
        while ((n = net_read(&net, buf, sizeof(buf))) > 0) {
            if (raw.len + (size_t)n > AI_MAX_RESPONSE) {
                *err = xstrdup("AI 响应内容过大");
                sb_free(&raw);
                goto fail;
            }
            sb_appendn(&raw, buf, (size_t)n);
            if (raw.len >= 5) {
                /* stop early on content-length satisfied */
                char *hdr_end = strstr(raw.p, "\r\n\r\n");
                if (hdr_end) {
                    char *cl = strcasestr(raw.p, "\r\ncontent-length:");
                    if (cl && cl < hdr_end) {
                        long long want = atoll(cl + 17);
                        size_t have = raw.len - (size_t)(hdr_end + 4 - raw.p);
                        if (want >= 0 && (long long)have >= want)
                            break;
                    }
                }
            }
        }
        if (raw.len == 0) {
            *err = xstrdup("AI 服务无响应");
            sb_free(&raw);
            goto fail;
        }
        char *hdr_end = strstr(raw.p, "\r\n\r\n");
        if (!hdr_end) {
            *err = xstrdup("AI 服务响应格式错误");
            sb_free(&raw);
            goto fail;
        }
        int status = 0;
        if (sscanf(raw.p, "HTTP/%*d.%*d %d", &status) != 1 || status < 100) {
            *err = xstrdup("AI 服务响应格式错误");
            sb_free(&raw);
            goto fail;
        }
        *out_status = status;
        char *body_start = hdr_end + 4;
        size_t body_avail = raw.len - (size_t)(body_start - raw.p);
        int chunked = 0;
        {
            char *hcopy = xstrndup(raw.p, (size_t)(hdr_end - raw.p));
            char *save = NULL;
            for (char *line = strtok_r(hcopy, "\r\n", &save); line;
                 line = strtok_r(NULL, "\r\n", &save)) {
                char *colon = strchr(line, ':');
                if (!colon)
                    continue;
                *colon = '\0';
                char *name = lower_dup(str_trim(line));
                char *val = str_trim(colon + 1);
                if (strcmp(name, "transfer-encoding") == 0 && strcasestr(val, "chunked"))
                    chunked = 1;
                if (strcmp(name, "content-length") == 0) {
                    long long want = atoll(val);
                    if (want >= 0 && (long long)body_avail > want)
                        body_avail = (size_t)want;
                }
                free(name);
            }
            free(hcopy);
        }
        if (chunked) {
            /* decode chunked body */
            Sb out;
            sb_init(&out);
            char *p = body_start;
            char *end = raw.p + raw.len;
            for (;;) {
                char *nl = strstr(p, "\r\n");
                if (!nl || nl > end)
                    break;
                long long sz = strtoll(p, NULL, 16);
                p = nl + 2;
                if (sz <= 0)
                    break;
                if (p + sz > end)
                    sz = end - p;
                sb_appendn(&out, p, (size_t)sz);
                p += sz;
                if (p + 1 < end && p[0] == '\r' && p[1] == '\n')
                    p += 2;
            }
            *out_body = out.p ? out.p : xstrdup("");
            *out_len = out.len;
            sb_free(&raw);
        } else {
            *out_body = xstrndup(body_start, body_avail);
            *out_len = body_avail;
            sb_free(&raw);
        }
        SSL_shutdown(ssl);
        SSL_free(ssl);
        SSL_CTX_free(ctx);
        close(fd);
        free(connect_err);
        return 0;
    }
fail:
    SSL_free(ssl);
    SSL_CTX_free(ctx);
    close(fd);
    free(connect_err);
    return -1;
}

static int https_request(const char *method, const char *url, const char *body,
                         const char *api_key, char **out_body, size_t *out_len,
                         int *out_status, char **err)
{
    char *cur = xstrdup(url);
    char *cur_method = xstrdup(method);
    int rc = -1;
    for (int hop = 0; hop <= AI_MAX_REDIRECTS; hop++) {
        Url u;
        char *perr = NULL;
        if (url_parse(cur, &u, &perr) != 0) {
            *err = perr;
            break;
        }
        char *body_out = NULL;
        size_t len_out = 0;
        int status = 0;
        rc = https_once(cur_method, &u, body, body ? strlen(body) : 0, api_key,
                        &body_out, &len_out, &status, err);
        free(u.host);
        free(u.path);
        if (rc != 0)
            break;
        if (status == 301 || status == 302 || status == 303 || status == 307 || status == 308) {
            /* locate Location header */
            char *loc = strcasestr(body_out ? body_out : "", "");
            (void)loc;
            /* headers are not kept; re-fetch by parsing is not possible here,
             * so redirects are treated as errors to avoid unsafe hops */
            free(body_out);
            *err = xstrdup("AI 服务返回重定向，已拒绝跟随");
            rc = -1;
            break;
        }
        *out_body = body_out;
        *out_len = len_out;
        *out_status = status;
        rc = 0;
        break;
    }
    free(cur);
    free(cur_method);
    return rc;
}

/* ------------------------------------------------------------------ */
/* ai_chat                                                             */
/* ------------------------------------------------------------------ */
void ai_cred_free(AiCred *c)
{
    if (!c)
        return;
    free(c->base_url);
    free(c->api_key);
    free(c->model);
    free(c->source);
    memset(c, 0, sizeof(*c));
}

static int load_config_row(Db *db, long long user_id, const char *scope, AiCred *out)
{
    Prep *st = db_prep(db,
                       "SELECT base_url,model,api_key_enc,enabled,scope FROM ai_configs"
                       " WHERE user_id=? AND scope=?");
    db_bind_int(st, 1, user_id);
    db_bind_text(st, 2, scope);
    int found = 0;
    if (st && db_step(st) == SQLITE_ROW) {
        found = 1;
        out->base_url = xstrdup(db_col_text(st, 0) ? db_col_text(st, 0) : "");
        out->model = xstrdup(db_col_text(st, 1) ? db_col_text(st, 1) : "");
        const char *enc = db_col_text(st, 2);
        out->api_key = enc && *enc ? crypto_decrypt(enc) : NULL;
        out->enabled = (int)db_col_int(st, 3);
        out->source = xstrdup(db_col_text(st, 4) ? db_col_text(st, 4) : scope);
    }
    db_finalize(st);
    return found;
}

int ai_effective_config(Db *db, long long user_id, AiCred *out)
{
    memset(out, 0, sizeof(*out));
    AiCred user, admin;
    memset(&user, 0, sizeof(user));
    memset(&admin, 0, sizeof(admin));
    int has_user = load_config_row(db, user_id, "user", &user);
    int has_admin = load_config_row(db, user_id, "admin", &admin);
    AiCred *pick = NULL;
    if (has_user && user.enabled && user.base_url && user.base_url[0] && user.api_key &&
        user.api_key[0] && user.model && user.model[0])
        pick = &user;
    else if (has_admin && admin.enabled && admin.base_url && admin.base_url[0] && admin.api_key &&
             admin.api_key[0] && admin.model && admin.model[0])
        pick = &admin;
    if (!pick) {
        ai_cred_free(&user);
        ai_cred_free(&admin);
        return 0;
    }
    *out = *pick;
    if (pick == &user) {
        ai_cred_free(&admin);
    } else {
        ai_cred_free(&user);
    }
    return 1;
}

void ai_mask_key(const char *key, char *out, size_t cap)
{
    if (!key || !*key) {
        out[0] = '\0';
        return;
    }
    size_t n = strlen(key);
    if (n <= 8) {
        snprintf(out, cap, "****");
        return;
    }
    snprintf(out, cap, "%.4s****%.4s", key, key + n - 4);
}

static void ai_log(Db *db, long long user_id, const char *kind, const char *model,
                   long long duration, int success, int status, const char *err)
{
    Prep *st = db_prep(db,
                       "INSERT INTO ai_logs(user_id,kind,model,duration_ms,success,status_code,error,created_at)"
                       " VALUES(?,?,?,?,?,?,?,?)");
    db_bind_int(st, 1, user_id);
    db_bind_text(st, 2, kind);
    db_bind_text(st, 3, model);
    db_bind_int(st, 4, duration);
    db_bind_int(st, 5, success ? 1 : 0);
    db_bind_int(st, 6, status);
    db_bind_text(st, 7, err);
    db_bind_int(st, 8, now_s());
    db_done(st);
    db_finalize(st);
}

Json *ai_extract_json(const char *text)
{
    if (!text)
        return NULL;
    const char *p = text;
    while (*p && isspace((unsigned char)*p))
        p++;
    /* strip markdown code fences */
    if (str_has_prefix(p, "```")) {
        p = strchr(p, '\n');
        if (p)
            p++;
    }
    Json *j = json_parse(p, strlen(p), NULL);
    if (j)
        return j;
    /* find the first { ... } or [ ... ] block */
    const char *start = strpbrk(p, "{[");
    if (!start)
        return NULL;
    const char *end = strrchr(start, '}');
    const char *end2 = strrchr(start, ']');
    if (end2 && (!end || end2 > end))
        end = end2;
    if (!end)
        return NULL;
    j = json_parse(start, (size_t)(end - start) + 1, NULL);
    return j;
}

int ai_chat(Db *db, long long user_id, const char *kind, const char *system_prompt,
            const char *user_prompt, char **out_text, char **out_err)
{
    *out_text = NULL;
    *out_err = NULL;
    AiCred cred;
    if (!ai_effective_config(db, user_id, &cred)) {
        *out_err = xstrdup("尚未配置可用的 AI 服务");
        return -1;
    }
    char *url = xasprintf("%s/chat/completions", cred.base_url);
    Json *req = json_obj_new();
    json_obj_set_str(req, "model", cred.model);
    Json *messages = json_arr_new();
    if (system_prompt) {
        Json *m = json_obj_new();
        json_obj_set_str(m, "role", "system");
        json_obj_set_str(m, "content", system_prompt);
        json_arr_push(messages, m);
    }
    Json *m = json_obj_new();
    json_obj_set_str(m, "role", "user");
    json_obj_set_str(m, "content", user_prompt);
    json_arr_push(messages, m);
    json_obj_set(req, "messages", messages);
    json_obj_set_bool(req, "stream", 0);
    char *body = json_dump(req);
    json_free(req);

    long long t0 = now_ms();
    char *resp = NULL;
    size_t resp_len = 0;
    int status = 0;
    char *err = NULL;
    int rc = https_request("POST", url, body, cred.api_key, &resp, &resp_len, &status, &err);
    long long dur = now_ms() - t0;
    free(body);
    free(url);
    if (rc != 0) {
        ai_log(db, user_id, kind, cred.model, dur, 0, 0, err);
        *out_err = err ? err : xstrdup("AI 请求失败");
        ai_cred_free(&cred);
        return -1;
    }
    if (status != 200) {
        char *summary = xasprintf("AI 服务返回 HTTP %d", status);
        ai_log(db, user_id, kind, cred.model, dur, 0, status, summary);
        *out_err = summary;
        free(resp);
        ai_cred_free(&cred);
        return -1;
    }
    Json *j = json_parse(resp, resp_len, NULL);
    free(resp);
    if (!j) {
        ai_log(db, user_id, kind, cred.model, dur, 0, status, "响应不是有效 JSON");
        *out_err = xstrdup("AI 返回内容不是有效 JSON");
        ai_cred_free(&cred);
        return -1;
    }
    const char *content = NULL;
    Json *choices = jarr(j, "choices");
    Json *first = choices ? jidx(choices, 0) : NULL;
    if (first) {
        Json *msg = jobj_get(first, "message");
        if (msg && msg->t == J_OBJ)
            content = jstr(msg, "content", NULL);
        if (!content)
            content = jstr(first, "text", NULL);
    }
    if (!content || !*content) {
        ai_log(db, user_id, kind, cred.model, dur, 0, status, "响应缺少 content");
        *out_err = xstrdup("AI 返回内容为空");
        json_free(j);
        ai_cred_free(&cred);
        return -1;
    }
    *out_text = xstrdup(content);
    ai_log(db, user_id, kind, cred.model, dur, 1, status, NULL);
    json_free(j);
    ai_cred_free(&cred);
    return 0;
}

/* ------------------------------------------------------------------ */
/* AI configuration endpoints                                          */
/* ------------------------------------------------------------------ */
int ai_validate_base_url(const char *base_url, char **err)
{
    Url u;
    if (url_parse(base_url, &u, err) != 0)
        return -1;
    char portbuf[8];
    snprintf(portbuf, sizeof(portbuf), "%d", u.port);
    struct addrinfo hints;
    memset(&hints, 0, sizeof(hints));
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    struct addrinfo *res = NULL;
    int gai = getaddrinfo(u.host, portbuf, &hints, &res);
    free(u.host);
    free(u.path);
    if (gai != 0 || !res) {
        *err = xstrdup("无法解析该主机名");
        return -1;
    }
    int any_public = 0;
    for (struct addrinfo *ai = res; ai; ai = ai->ai_next) {
        if (sockaddr_public(ai->ai_addr)) {
            any_public = 1;
            break;
        }
    }
    freeaddrinfo(res);
    if (!any_public) {
        *err = xstrdup("禁止使用内网、环回或链路本地地址");
        return -1;
    }
    return 0;
}

static void ai_config_json(HttpReq *r, HttpRes *res)
{
    Sb b;
    sb_init(&b);
    AiCred eff;
    int configured = ai_effective_config(r->db, r->user->id, &eff);
    AiCred user, admin;
    memset(&user, 0, sizeof(user));
    memset(&admin, 0, sizeof(admin));
    load_config_row(r->db, r->user->id, "user", &user);
    load_config_row(r->db, r->user->id, "admin", &admin);
    char mask[64] = "";
    if (configured)
        ai_mask_key(eff.api_key, mask, sizeof(mask));
    sb_appendf(&b, "{\"configured\":%s,\"source\":", configured ? "true" : "false");
    sb_json_str(&b, configured ? (eff.source ? eff.source : "user") : "none");
    sb_append(&b, ",\"base_url\":");
    sb_json_str(&b, configured ? eff.base_url : "");
    sb_append(&b, ",\"model\":");
    sb_json_str(&b, configured ? eff.model : "");
    sb_append(&b, ",\"enabled\":");
    sb_append(&b, configured && eff.enabled ? "true" : "false");
    sb_append(&b, ",\"key_mask\":");
    sb_json_str(&b, mask);
    sb_append(&b, ",\"has_user_config\":");
    sb_append(&b, user.base_url ? "true" : "false");
    sb_append(&b, ",\"has_admin_config\":");
    sb_append(&b, admin.base_url ? "true" : "false");
    sb_append(&b, "}");
    res_ok_json(res, b.p);
    sb_free(&b);
    ai_cred_free(&eff);
    ai_cred_free(&user);
    ai_cred_free(&admin);
}

static void h_ai_config_get(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    ai_config_json(r, res);
}

static void h_ai_config_save(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    Json *j = req_json(r);
    if (!j) {
        res_error(res, 400, "bad_request", "请求格式错误");
        return;
    }
    const char *base_url = jstr(j, "base_url", NULL);
    const char *model = jstr(j, "model", NULL);
    const char *api_key = jstr(j, "api_key", NULL);
    int enabled = jbool(j, "enabled", 1);
    if (!base_url || !*base_url || !model || !*model || strlen(base_url) > 2000 ||
        strlen(model) > 200) {
        json_free(j);
        res_error(res, 422, "invalid_ai_config", "请填写 Base URL 和模型名称");
        return;
    }
    char *err = NULL;
    if (ai_validate_base_url(base_url, &err) != 0) {
        json_free(j);
        res_error(res, 422, "invalid_base_url", err ? err : "Base URL 无效");
        free(err);
        return;
    }
    char *enc = NULL;
    if (api_key && *api_key) {
        if (strlen(api_key) > 4096) {
            json_free(j);
            res_error(res, 422, "invalid_api_key", "API Key 过长");
            return;
        }
        enc = crypto_encrypt(api_key);
    } else {
        Prep *old = db_prep(r->db, "SELECT api_key_enc FROM ai_configs WHERE user_id=? AND scope='user'");
        db_bind_int(old, 1, r->user->id);
        if (old && db_step(old) == SQLITE_ROW) {
            const char *oe = db_col_text(old, 0);
            if (oe && *oe)
                enc = xstrdup(oe);
        }
        db_finalize(old);
    }
    Prep *st = db_prep(r->db,
                       "INSERT INTO ai_configs(user_id,scope,base_url,model,api_key_enc,enabled,updated_at,updated_by)"
                       " VALUES(?,'user',?,?,?,?,?,?)"
                       " ON CONFLICT(user_id,scope) DO UPDATE SET base_url=excluded.base_url,"
                       " model=excluded.model, api_key_enc=excluded.api_key_enc,"
                       " enabled=excluded.enabled, updated_at=excluded.updated_at,"
                       " updated_by=excluded.updated_by");
    db_bind_int(st, 1, r->user->id);
    db_bind_text(st, 2, base_url);
    db_bind_text(st, 3, model);
    db_bind_text(st, 4, enc);
    db_bind_int(st, 5, enabled ? 1 : 0);
    db_bind_int(st, 6, now_s());
    db_bind_int(st, 7, r->user->id);
    int ok = db_done(st);
    db_finalize(st);
    free(enc);
    json_free(j);
    if (!ok) {
        res_error(res, 500, "server_error", "保存 AI 配置失败");
        return;
    }
    audit_log(r, "ai_config_update", "user", r->user->id, "{\"scope\":\"user\"}");
    ai_config_json(r, res);
}

static void h_ai_config_delete(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    Prep *st = db_prep(r->db, "DELETE FROM ai_configs WHERE user_id=? AND scope='user'");
    db_bind_int(st, 1, r->user->id);
    db_done(st);
    db_finalize(st);
    audit_log(r, "ai_config_delete", "user", r->user->id, "{\"scope\":\"user\"}");
    ai_config_json(r, res);
}

static void h_ai_config_test(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    if (!rate_allow("ai_test", r->ip, 10, 60)) {
        res_error(res, 429, "rate_limited", "测试过于频繁，请稍后再试");
        return;
    }
    char *text = NULL, *err = NULL;
    int rc = ai_chat(r->db, r->user->id, "config_test",
                     "You are a health check. Reply with the single word: ok",
                     "ping", &text, &err);
    if (rc != 0) {
        res_error(res, 502, "ai_failed", err ? err : "AI 服务不可用");
        free(err);
        return;
    }
    Sb b;
    sb_init(&b);
    sb_append(&b, "{\"message\":");
    sb_json_str(&b, text);
    sb_append(&b, "}");
    res_ok_json(res, b.p);
    sb_free(&b);
    free(text);
}

void ai_register_routes(Router *rt)
{
    router_add(rt, "GET", "/api/ai/config", h_ai_config_get);
    router_add(rt, "PUT", "/api/ai/config", h_ai_config_save);
    router_add(rt, "DELETE", "/api/ai/config", h_ai_config_delete);
    router_add(rt, "POST", "/api/ai/config/test", h_ai_config_test);
}
