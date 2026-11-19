#include "qb.h"

#include <arpa/inet.h>
#include <ctype.h>
#include <errno.h>
#include <fcntl.h>
#include <netdb.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <pthread.h>
#include <signal.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <unistd.h>

#define MAX_HEADER_BYTES (32 * 1024)
#define MAX_BODY_BYTES (4 * 1024 * 1024)
#define MAX_CONNS 256
#define KEEPALIVE_IDLE_SEC 5

static Router *g_router;
static volatile sig_atomic_t g_stop;
static int g_listen_fd = -1;
static int g_conn_count;

/* ------------------------------------------------------------------ */
/* response helpers                                                    */
/* ------------------------------------------------------------------ */
void res_init(HttpRes *res)
{
    memset(res, 0, sizeof(*res));
    sb_init(&res->body);
    res->status = 200;
    res->fd = -1;
    res->ctype = xstrdup("application/json; charset=utf-8");
}

void res_free(HttpRes *res)
{
    sb_free(&res->body);
    free(res->ctype);
    free(res->headers);
    if (res->fd >= 0) {
        close(res->fd);
        res->fd = -1;
    }
}

void res_add_header(HttpRes *res, const char *line)
{
    if (!res->headers)
        res->headers = xstrdup("");
    char *n = xasprintf("%s%s\r\n", res->headers, line);
    free(res->headers);
    res->headers = n;
}

void res_json(HttpRes *res, int status, const char *json)
{
    res->status = status;
    free(res->ctype);
    res->ctype = xstrdup("application/json; charset=utf-8");
    sb_reset(&res->body);
    sb_append(&res->body, json ? json : "null");
}

void res_json_sb(HttpRes *res, int status, Sb *sb)
{
    res->status = status;
    free(res->ctype);
    res->ctype = xstrdup("application/json; charset=utf-8");
    sb_free(&res->body);
    res->body = *sb;
    sb_init(sb);
}

void res_ok_json(HttpRes *res, const char *data_json)
{
    Sb b;
    sb_init(&b);
    sb_append(&b, "{\"ok\":true,\"data\":");
    sb_append(&b, data_json ? data_json : "null");
    sb_append(&b, "}");
    res_json_sb(res, 200, &b);
}

void res_error(HttpRes *res, int status, const char *code, const char *msg)
{
    Sb b;
    sb_init(&b);
    sb_append(&b, "{\"ok\":false,\"error\":{\"code\":");
    sb_json_str(&b, code ? code : "error");
    sb_append(&b, ",\"message\":");
    sb_json_str(&b, msg ? msg : "请求失败");
    sb_append(&b, "}}");
    res_json_sb(res, status, &b);
}

void res_file(HttpRes *res, const char *path, const char *ctype)
{
    int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) {
        res_error(res, 404, "not_found", "文件不存在");
        return;
    }
    struct stat st;
    if (fstat(fd, &st) != 0 || !S_ISREG(st.st_mode)) {
        close(fd);
        res_error(res, 404, "not_found", "文件不存在");
        return;
    }
    res->is_file = 1;
    res->fd = fd;
    res->fd_off = 0;
    res->fd_len = (size_t)st.st_size;
    res->status = 200;
    free(res->ctype);
    res->ctype = xstrdup(ctype);
}

void res_redirect(HttpRes *res, const char *location)
{
    res->status = 302;
    char *h = xasprintf("Location: %s", location);
    res_add_header(res, h);
    free(h);
}

/* ------------------------------------------------------------------ */
/* request helpers                                                     */
/* ------------------------------------------------------------------ */
const char *req_header(HttpReq *r, const char *name)
{
    for (int i = 0; i < r->nhdrs; i++) {
        if (str_ieq(r->hdrs[i].name, name))
            return r->hdrs[i].value;
    }
    return NULL;
}

char *req_cookie(HttpReq *r, const char *name)
{
    const char *ck = req_header(r, "Cookie");
    if (!ck)
        return NULL;
    size_t nlen = strlen(name);
    const char *p = ck;
    while (*p) {
        while (*p == ' ' || *p == ';')
            p++;
        const char *eq = strchr(p, '=');
        if (!eq)
            break;
        size_t klen = (size_t)(eq - p);
        const char *semi = strchr(eq + 1, ';');
        const char *vend = semi ? semi : eq + 1 + strlen(eq + 1);
        if (klen == nlen && strncmp(p, name, nlen) == 0)
            return xstrndup(eq + 1, (size_t)(vend - eq - 1));
        p = vend;
    }
    return NULL;
}

char *qget(HttpReq *r, const char *key)
{
    if (!r->query)
        return NULL;
    size_t klen = strlen(key);
    const char *p = r->query;
    while (*p) {
        const char *amp = strchr(p, '&');
        const char *end = amp ? amp : p + strlen(p);
        const char *eq = memchr(p, '=', (size_t)(end - p));
        const char *kend = eq ? eq : end;
        if ((size_t)(kend - p) == klen && strncmp(p, key, klen) == 0) {
            if (!eq)
                return xstrdup("");
            return url_decode(eq + 1, (size_t)(end - eq - 1));
        }
        p = end;
        if (*p == '&')
            p++;
    }
    return NULL;
}

Json *req_json(HttpReq *r)
{
    if (!r->body || r->body_len == 0)
        return NULL;
    char *err = NULL;
    Json *j = json_parse(r->body, r->body_len, &err);
    if (!j) {
        log_warn("invalid JSON body: %s", err ? err : "?");
        free(err);
    }
    return j;
}

int req_is_state_changing(HttpReq *r)
{
    return strcmp(r->method, "POST") == 0 || strcmp(r->method, "PUT") == 0 ||
           strcmp(r->method, "PATCH") == 0 || strcmp(r->method, "DELETE") == 0;
}

/* ------------------------------------------------------------------ */
/* router                                                              */
/* ------------------------------------------------------------------ */
void router_add(Router *rt, const char *method, const char *pattern, Handler fn)
{
    Route *r = xcalloc(1, sizeof(*r));
    r->method = xstrdup(method);
    r->pattern = xstrdup(pattern);
    r->fn = fn;
    r->next = rt->head;
    rt->head = r;
}

static int pattern_match(const char *pattern, const char *path, const char **params,
                         int max_params, char bufs[][256])
{
    int np = 0;
    const char *p = pattern;
    const char *q = path;
    for (;;) {
        while (*p == '/')
            p++;
        while (*q == '/')
            q++;
        if (!*p && !*q)
            return np;
        if (!*p || !*q)
            return -1;
        const char *pe = strchr(p, '/');
        if (!pe)
            pe = p + strlen(p);
        const char *qe = strchr(q, '/');
        if (!qe)
            qe = q + strlen(q);
        size_t plen = (size_t)(pe - p);
        size_t qlen = (size_t)(qe - q);
        if (plen && p[0] == ':') {
            if (np >= max_params)
                return -1;
            if (qlen >= 256)
                return -1;
            char *dec = url_decode(q, qlen);
            size_t dl = strlen(dec);
            if (dl >= 256) {
                free(dec);
                return -1;
            }
            memcpy(bufs[np], dec, dl + 1);
            free(dec);
            params[np] = bufs[np];
            np++;
        } else {
            if (plen != qlen || strncmp(p, q, plen) != 0)
                return -1;
        }
        p = *pe ? pe + 1 : pe;
        q = *qe ? qe + 1 : qe;
    }
}

void router_dispatch(Router *rt, HttpReq *r, HttpRes *res)
{
    const char *params[8];
    char bufs[8][256];
    for (Route *it = rt->head; it; it = it->next) {
        if (strcmp(it->method, r->method) != 0 && !(strcmp(r->method, "HEAD") == 0 &&
                                                    strcmp(it->method, "GET") == 0))
            continue;
        r->nparams = pattern_match(it->pattern, r->path, params, 8, bufs);
        if (r->nparams < 0) {
            r->nparams = 0;
            continue;
        }
        for (int i = 0; i < r->nparams; i++)
            r->params[i] = params[i];
        it->fn(r, res);
        return;
    }
    /* HEAD: fall back to GET */
    if (strcmp(r->method, "HEAD") == 0) {
        strcpy(r->method, "GET");
        for (Route *it = rt->head; it; it = it->next) {
            if (strcmp(it->method, "GET") != 0)
                continue;
            r->nparams = pattern_match(it->pattern, r->path, params, 8, bufs);
            if (r->nparams < 0) {
                r->nparams = 0;
                continue;
            }
            for (int i = 0; i < r->nparams; i++)
                r->params[i] = params[i];
            it->fn(r, res);
            return;
        }
    }
    if (str_has_prefix(r->path, "/api/"))
        res_error(res, 404, "not_found", "接口不存在");
    else
        res_error(res, 404, "not_found", "页面不存在");
}

/* ------------------------------------------------------------------ */
/* rate limiting                                                       */
/* ------------------------------------------------------------------ */
#define RL_SLOTS 1024
typedef struct {
    char key[96];
    long long window_start;
    int count;
} RlSlot;
static RlSlot g_rl[RL_SLOTS];
static pthread_mutex_t g_rl_mu = PTHREAD_MUTEX_INITIALIZER;

static unsigned rl_hash(const char *s)
{
    unsigned h = 2166136261u;
    while (*s) {
        h ^= (unsigned char)*s++;
        h *= 16777619u;
    }
    return h;
}

int rate_allow(const char *bucket, const char *ip, int limit, int window_sec)
{
    if (!bucket)
        return 1;
    char key[96];
    snprintf(key, sizeof(key), "%s|%s", bucket, ip ? ip : "?");
    long long now = now_s();
    unsigned h = rl_hash(key) % RL_SLOTS;
    int ok = 1;
    pthread_mutex_lock(&g_rl_mu);
    for (int probe = 0; probe < 16; probe++) {
        RlSlot *s = &g_rl[(h + (unsigned)probe) % RL_SLOTS];
        if (!s->key[0] || strcmp(s->key, key) == 0) {
            if (!s->key[0]) {
                snprintf(s->key, sizeof(s->key), "%s", key);
                s->window_start = now;
                s->count = 0;
            }
            if (now - s->window_start >= window_sec) {
                s->window_start = now;
                s->count = 0;
            }
            s->count++;
            ok = s->count <= limit;
            break;
        }
    }
    pthread_mutex_unlock(&g_rl_mu);
    return ok;
}

/* ------------------------------------------------------------------ */
/* static assets                                                       */
/* ------------------------------------------------------------------ */
static const struct {
    const char *ext;
    const char *mime;
} MIME[] = {
    {".html", "text/html; charset=utf-8"},
    {".css", "text/css; charset=utf-8"},
    {".js", "text/javascript; charset=utf-8"},
    {".mjs", "text/javascript; charset=utf-8"},
    {".json", "application/json; charset=utf-8"},
    {".svg", "image/svg+xml"},
    {".png", "image/png"},
    {".jpg", "image/jpeg"},
    {".jpeg", "image/jpeg"},
    {".webp", "image/webp"},
    {".ico", "image/x-icon"},
    {".woff2", "font/woff2"},
    {".txt", "text/plain; charset=utf-8"},
    {".md", "text/plain; charset=utf-8"},
    {".map", "application/json; charset=utf-8"},
};

static const char *mime_for(const char *path)
{
    const char *dot = strrchr(path, '.');
    if (dot) {
        for (size_t i = 0; i < sizeof(MIME) / sizeof(MIME[0]); i++) {
            if (str_ieq(dot, MIME[i].ext))
                return MIME[i].mime;
        }
    }
    return "application/octet-stream";
}

static int safe_rel_path(const char *p)
{
    if (!p || !*p)
        return 0;
    if (p[0] == '/' || strstr(p, "..") || strchr(p, '\\'))
        return 0;
    for (const char *c = p; *c; c++) {
        if ((unsigned char)*c < 0x20)
            return 0;
    }
    return 1;
}

static void serve_static(HttpReq *r, HttpRes *res)
{
    char *rel = url_decode(r->path, strlen(r->path));
    const char *p = rel;
    while (*p == '/')
        p++;
    if (!*p) {
        free(rel);
        rel = xstrdup("index.html");
        p = rel;
    }
    int has_ext = strrchr(p, '.') != NULL;
    if (!safe_rel_path(p)) {
        free(rel);
        res_error(res, 404, "not_found", "页面不存在");
        return;
    }
    char *full = path_join(g_cfg.web_dir, p);
    if (!file_exists(full) && !has_ext) {
        free(full);
        free(rel);
        full = path_join(g_cfg.web_dir, "index.html");
        rel = xstrdup("index.html");
    }
    free(rel);
    if (!file_exists(full)) {
        free(full);
        res_error(res, 404, "not_found", "页面不存在");
        return;
    }
    const char *mime = mime_for(full);
    if (str_has_prefix(mime, "text/html") || str_has_prefix(mime, "text/javascript") ||
        str_has_prefix(mime, "text/css")) {
        res_add_header(res, "Cache-Control: no-cache");
        res_add_header(res, "Content-Security-Policy: default-src 'self'; img-src 'self' data:; "
                            "style-src 'self' 'unsafe-inline'; script-src 'self'; "
                            "connect-src 'self'; base-uri 'none'; form-action 'self'; "
                            "frame-ancestors 'none'");
    } else {
        res_add_header(res, "Cache-Control: public, max-age=3600");
    }
    res_file(res, full, mime);
    free(full);
}

/* ------------------------------------------------------------------ */
/* request parsing                                                     */
/* ------------------------------------------------------------------ */
static int read_more(int fd, char **buf, size_t *len, size_t *cap)
{
    if (*len + 4096 + 1 > *cap) {
        *cap = (*cap ? *cap * 2 : 8192) + 4096;
        *buf = xrealloc(*buf, *cap);
    }
    ssize_t n = recv(fd, *buf + *len, *cap - *len - 1, 0);
    if (n <= 0)
        return (int)n;
    *len += (size_t)n;
    (*buf)[*len] = '\0';
    return 1;
}

static int read_header_block(int fd, char **buf, size_t *len, size_t *cap)
{
    for (;;) {
        if (*buf) {
            char *end = strstr(*buf, "\r\n\r\n");
            if (end)
                return 1;
            if (*len > MAX_HEADER_BYTES)
                return -2;
        }
        int rc = read_more(fd, buf, len, cap);
        if (rc <= 0)
            return rc;
    }
}

static void free_req(HttpReq *r)
{
    free(r->method);
    free(r->path);
    free(r->query);
    for (int i = 0; i < r->nhdrs; i++) {
        free(r->hdrs[i].name);
        free(r->hdrs[i].value);
    }
    free(r->hdrs);
    free(r->body);
    free(r->ip);
    if (r->user) {
        free(r->user->username);
        free(r->user->role);
        free(r->user->status);
        free(r->user);
    }
    if (r->sess) {
        free(r->sess->csrf);
        free(r->sess);
    }
}

static int parse_request_head(char *head, HttpReq *r)
{
    char *line_end = strstr(head, "\r\n");
    if (!line_end)
        return -1;
    *line_end = '\0';
    char method[16], target[2048], version[16];
    if (sscanf(head, "%15s %2047s %15s", method, target, version) != 3)
        return -1;
    if (strncmp(version, "HTTP/1.", 7) != 0)
        return -1;
    r->method = xstrdup(method);
    char *q = strchr(target, '?');
    if (q) {
        *q = '\0';
        r->query = xstrdup(q + 1);
        for (char *c = r->query; *c; c++) {
            if (*c == '#') {
                *c = '\0';
                break;
            }
        }
    }
    r->path = xstrdup(target);
    /* absolute-form target */
    if (str_has_prefix(r->path, "http://") || str_has_prefix(r->path, "https://")) {
        char *slash = strchr(r->path + 8, '/');
        char *np = xstrdup(slash ? slash : "/");
        free(r->path);
        r->path = np;
    }

    char *p = line_end + 2;
    while (p && *p) {
        char *e = strstr(p, "\r\n");
        if (!e)
            break;
        if (e == p)
            break;
        *e = '\0';
        char *colon = strchr(p, ':');
        if (colon) {
            *colon = '\0';
            char *val = str_trim(colon + 1);
            r->hdrs = xrealloc(r->hdrs, sizeof(Hdr) * (size_t)(r->nhdrs + 1));
            r->hdrs[r->nhdrs].name = xstrdup(str_trim(p));
            r->hdrs[r->nhdrs].value = xstrdup(val);
            r->nhdrs++;
        }
        p = e + 2;
    }
    return 0;
}

static void set_socket_timeouts(int fd, int sec)
{
    struct timeval tv;
    tv.tv_sec = sec;
    tv.tv_usec = 0;
    setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
    setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv));
}

/* ------------------------------------------------------------------ */
/* response writing                                                    */
/* ------------------------------------------------------------------ */
static const char *status_text(int s)
{
    switch (s) {
    case 200: return "OK";
    case 201: return "Created";
    case 204: return "No Content";
    case 206: return "Partial Content";
    case 301: return "Moved Permanently";
    case 302: return "Found";
    case 304: return "Not Modified";
    case 400: return "Bad Request";
    case 401: return "Unauthorized";
    case 403: return "Forbidden";
    case 404: return "Not Found";
    case 405: return "Method Not Allowed";
    case 409: return "Conflict";
    case 411: return "Length Required";
    case 413: return "Payload Too Large";
    case 415: return "Unsupported Media Type";
    case 422: return "Unprocessable Entity";
    case 429: return "Too Many Requests";
    case 500: return "Internal Server Error";
    case 502: return "Bad Gateway";
    case 503: return "Service Unavailable";
    default: return "OK";
    }
}

static int write_all(int fd, const char *buf, size_t len)
{
    size_t off = 0;
    while (off < len) {
        ssize_t n = send(fd, buf + off, len - off, MSG_NOSIGNAL);
        if (n <= 0) {
            if (n < 0 && errno == EINTR)
                continue;
            return -1;
        }
        off += (size_t)n;
    }
    return 0;
}

static int send_response(int fd, HttpRes *res, int head_only)
{
    Sb h;
    sb_init(&h);
    sb_appendf(&h, "HTTP/1.1 %d %s\r\n", res->status, status_text(res->status));
    sb_appendf(&h, "Date: ");
    {
        char ts[64];
        time_t t = time(NULL);
        struct tm tmv;
        gmtime_r(&t, &tmv);
        strftime(ts, sizeof(ts), "%a, %d %b %Y %H:%M:%S GMT", &tmv);
        sb_append(&h, ts);
        sb_append(&h, "\r\n");
    }
    sb_append(&h, "Server: qbank\r\n");
    sb_appendf(&h, "Content-Type: %s\r\n", res->ctype ? res->ctype : "application/json");
    size_t body_len = res->is_file ? res->fd_len : res->body.len;
    sb_appendf(&h, "Content-Length: %zu\r\n", body_len);
    sb_append(&h, "X-Content-Type-Options: nosniff\r\n");
    sb_append(&h, "X-Frame-Options: DENY\r\n");
    sb_append(&h, "Referrer-Policy: same-origin\r\n");
    sb_append(&h, "Permissions-Policy: geolocation=(), microphone=(), camera=()\r\n");
    if (res->headers)
        sb_append(&h, res->headers);
    sb_append(&h, "Connection: close\r\n\r\n");
    int rc = write_all(fd, h.p ? h.p : "", h.len);
    sb_free(&h);
    if (rc != 0 || head_only)
        return rc;
    if (res->is_file) {
        char buf[64 * 1024];
        size_t left = res->fd_len;
        off_t off = res->fd_off;
        while (left > 0) {
            size_t want = left < sizeof(buf) ? left : sizeof(buf);
            ssize_t n = pread(res->fd, buf, want, off);
            if (n <= 0)
                return -1;
            if (write_all(fd, buf, (size_t)n) != 0)
                return -1;
            off += n;
            left -= (size_t)n;
        }
        return 0;
    }
    if (res->body.len)
        return write_all(fd, res->body.p, res->body.len);
    return 0;
}

/* ------------------------------------------------------------------ */
/* connection handling                                                 */
/* ------------------------------------------------------------------ */
static void handle_connection(int fd, char *ip)
{
    set_socket_timeouts(fd, 15);
    int one = 1;
    setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof(one));

    for (;;) {
        char *buf = NULL;
        size_t len = 0, cap = 0;
        int rc = read_header_block(fd, &buf, &len, &cap);
        if (rc <= 0) {
            free(buf);
            return;
        }
        char *hdr_end = strstr(buf, "\r\n\r\n");
        size_t head_len = (size_t)(hdr_end - buf) + 4;
        HttpReq req;
        memset(&req, 0, sizeof(req));
        req.ip = xstrdup(ip);
        if (parse_request_head(buf, &req) != 0) {
            free(buf);
            free_req(&req);
            return;
        }
        if (strcmp(req.method, "GET") != 0 && strcmp(req.method, "HEAD") != 0 &&
            strcmp(req.method, "OPTIONS") != 0) {
            const char *te = req_header(&req, "Transfer-Encoding");
            if (te && strcasestr(te, "chunked")) {
                HttpRes res;
                res_init(&res);
                res_error(&res, 411, "length_required", "请使用 Content-Length 提交数据");
                send_response(fd, &res, 0);
                res_free(&res);
                free(buf);
                free_req(&req);
                return;
            }
        }
        long long clen = 0;
        const char *cl = req_header(&req, "Content-Length");
        if (cl) {
            if (!str_to_ll(cl, &clen) || clen < 0 || clen > MAX_BODY_BYTES) {
                HttpRes res;
                res_init(&res);
                res_error(&res, 413, "payload_too_large", "请求体过大");
                send_response(fd, &res, 0);
                res_free(&res);
                free(buf);
                free_req(&req);
                return;
            }
        }
        if (len > head_len) {
            req.body = xstrndup(buf + head_len, len - head_len);
            req.body_len = len - head_len;
        }
        free(buf);
        while ((long long)req.body_len < clen) {
            size_t want = (size_t)(clen - (long long)req.body_len);
            req.body = xrealloc(req.body, req.body_len + want + 1);
            ssize_t n = recv(fd, req.body + req.body_len, want, 0);
            if (n <= 0) {
                free_req(&req);
                return;
            }
            req.body_len += (size_t)n;
            req.body[req.body_len] = '\0';
        }
        if (req.body && req.body_len >= (size_t)clen)
            req.body[req.body_len] = '\0';

        HttpRes res;
        res_init(&res);
        req.db = db_acquire();
        auth_load(&req);
        if (req.user && req_is_state_changing(&req)) {
            if (!auth_csrf_ok(&req, &res)) {
                send_response(fd, &res, strcmp(req.method, "HEAD") == 0);
                res_free(&res);
                db_release(req.db);
                free_req(&req);
                return;
            }
        }
        if (str_has_prefix(req.path, "/api/") || strcmp(req.path, "/api") == 0) {
            router_dispatch(g_router, &req, &res);
        } else if (strcmp(req.method, "GET") == 0 || strcmp(req.method, "HEAD") == 0) {
            serve_static(&req, &res);
        } else {
            res_error(&res, 404, "not_found", "页面不存在");
        }
        if (req.sess)
            auth_touch_session(&req);
        int head_only = strcmp(req.method, "HEAD") == 0;
        send_response(fd, &res, head_only);
        res_free(&res);
        db_release(req.db);
        free_req(&req);
        return; /* Connection: close */
    }
}

typedef struct {
    int fd;
    char ip[64];
} ConnArg;

static void conn_count_dec(void);

static void *conn_thread(void *arg)
{
    ConnArg *ca = arg;
    handle_connection(ca->fd, ca->ip);
    close(ca->fd);
    free(ca);
    conn_count_dec();
    return NULL;
}

static void conn_count_dec(void)
{
    __sync_sub_and_fetch(&g_conn_count, 1);
}

void http_server_stop(void)
{
    g_stop = 1;
    if (g_listen_fd >= 0)
        shutdown(g_listen_fd, SHUT_RDWR);
}

int http_server_listen(int port)
{
    int fd = socket(AF_INET6, SOCK_STREAM, 0);
    int v6 = 1;
    if (fd >= 0) {
        int off = 0;
        setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &v6, sizeof(v6));
        setsockopt(fd, IPPROTO_IPV6, IPV6_V6ONLY, &off, sizeof(off));
        struct sockaddr_in6 a6;
        memset(&a6, 0, sizeof(a6));
        a6.sin6_family = AF_INET6;
        a6.sin6_addr = in6addr_any;
        a6.sin6_port = htons((uint16_t)port);
        if (bind(fd, (struct sockaddr *)&a6, sizeof(a6)) != 0) {
            close(fd);
            fd = -1;
        } else if (listen(fd, 128) != 0) {
            close(fd);
            fd = -1;
        }
    }
    if (fd < 0) {
        fd = socket(AF_INET, SOCK_STREAM, 0);
        if (fd < 0)
            die("cannot create listen socket");
        int on = 1;
        setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &on, sizeof(on));
        struct sockaddr_in a4;
        memset(&a4, 0, sizeof(a4));
        a4.sin_family = AF_INET;
        a4.sin_addr.s_addr = INADDR_ANY;
        a4.sin_port = htons((uint16_t)port);
        if (bind(fd, (struct sockaddr *)&a4, sizeof(a4)) != 0 || listen(fd, 128) != 0)
            die("cannot bind port %d: %s", port, strerror(errno));
    }
    g_listen_fd = fd;
    return fd;
}

void http_server_run(Router *rt)
{
    g_router = rt;
    int fd = http_server_listen(g_cfg.port);
    log_info("http server listening on port %d (web: %s)", g_cfg.port, g_cfg.web_dir);
    for (;;) {
        struct sockaddr_storage sa;
        socklen_t sl = sizeof(sa);
        int cfd = accept(fd, (struct sockaddr *)&sa, &sl);
        if (cfd < 0) {
            if (errno == EINTR)
                continue;
            if (g_stop)
                break;
            log_warn("accept failed: %s", strerror(errno));
            continue;
        }
        char ip[64] = "?";
        if (sa.ss_family == AF_INET) {
            struct sockaddr_in *s4 = (struct sockaddr_in *)&sa;
            inet_ntop(AF_INET, &s4->sin_addr, ip, sizeof(ip));
        } else if (sa.ss_family == AF_INET6) {
            struct sockaddr_in6 *s6 = (struct sockaddr_in6 *)&sa;
            inet_ntop(AF_INET6, &s6->sin6_addr, ip, sizeof(ip));
        }
        int cur = __sync_add_and_fetch(&g_conn_count, 1);
        if (cur > MAX_CONNS) {
            const char *busy = "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            send(cfd, busy, strlen(busy), MSG_NOSIGNAL);
            close(cfd);
            conn_count_dec();
            continue;
        }
        ConnArg *ca = xmalloc(sizeof(*ca));
        ca->fd = cfd;
        snprintf(ca->ip, sizeof(ca->ip), "%s", ip);
        pthread_t th;
        pthread_attr_t attr;
        pthread_attr_init(&attr);
        pthread_attr_setdetachstate(&attr, PTHREAD_CREATE_DETACHED);
        pthread_attr_setstacksize(&attr, 2 * 1024 * 1024);
        if (pthread_create(&th, &attr, conn_thread, ca) != 0) {
            close(cfd);
            free(ca);
            conn_count_dec();
        }
        pthread_attr_destroy(&attr);
    }
    if (fd >= 0)
        close(fd);
}
