#include "qb.h"

#include <ctype.h>
#include <openssl/crypto.h>
#include <pthread.h>
#include <unistd.h>

#define SESSION_COOKIE "qb_session"

static int valid_password(const char *p)
{
    size_t n = strlen(p ? p : "");
    return n >= 8 && n <= 128;
}

void auth_set_cookie(HttpRes *res, const char *token, long long max_age)
{
    char *line = xasprintf("Set-Cookie: " SESSION_COOKIE "=%s; Path=/; HttpOnly; SameSite=Strict; Max-Age=%lld%s",
                           token, max_age, g_cfg.cookie_secure ? "; Secure" : "");
    res_add_header(res, line);
    free(line);
}

void auth_clear_cookie(HttpRes *res)
{
    res_add_header(res, "Set-Cookie: " SESSION_COOKIE "=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0");
}

int auth_load(HttpReq *r)
{
    char *token = req_cookie(r, SESSION_COOKIE);
    if (!token)
        return 0;
    char *hash = sha256_hex(token, strlen(token));
    free(token);
    Prep *st = db_prep(r->db,
                       "SELECT s.id, s.user_id, s.csrf, s.expires_at, u.username, u.role, u.status, u.created_at"
                       " FROM sessions s JOIN users u ON u.id=s.user_id"
                       " WHERE s.token_hash=?");
    db_bind_text(st, 1, hash);
    free(hash);
    if (!st)
        return 0;
    int rc = db_step(st);
    if (rc != SQLITE_ROW) {
        db_finalize(st);
        return 0;
    }
    long long expires = db_col_int(st, 3);
    const char *status = db_col_text(st, 6);
    if (expires < now_s() || !status || strcmp(status, "active") != 0) {
        long long sid = db_col_int(st, 0);
        db_finalize(st);
        Prep *del = db_prep(r->db, "DELETE FROM sessions WHERE id=?");
        db_bind_int(del, 1, sid);
        db_done(del);
        db_finalize(del);
        return 0;
    }
    Session *s = xcalloc(1, sizeof(*s));
    s->id = db_col_int(st, 0);
    s->user_id = db_col_int(st, 1);
    s->csrf = xstrdup(db_col_text(st, 2) ? db_col_text(st, 2) : "");
    s->expires_at = expires;
    User *u = xcalloc(1, sizeof(*u));
    u->id = db_col_int(st, 1);
    u->username = xstrdup(db_col_text(st, 4) ? db_col_text(st, 4) : "");
    u->role = xstrdup(db_col_text(st, 5) ? db_col_text(st, 5) : "user");
    u->status = xstrdup(status);
    u->created_at = db_col_int(st, 7);
    db_finalize(st);
    r->user = u;
    r->sess = s;
    return 1;
}

void auth_touch_session(HttpReq *r)
{
    if (!r->sess || !r->db)
        return;
    long long now = now_s();
    long long new_exp = now + g_cfg.session_ttl;
    Prep *st = db_prep(r->db, "UPDATE sessions SET last_seen=?, expires_at=? WHERE id=? AND last_seen<?");
    db_bind_int(st, 1, now);
    db_bind_int(st, 2, new_exp);
    db_bind_int(st, 3, r->sess->id);
    db_bind_int(st, 4, now - 60);
    db_done(st);
    db_finalize(st);
    r->sess->expires_at = new_exp;
}

int auth_require_login(HttpReq *r, HttpRes *res)
{
    if (r->user)
        return 1;
    res_error(res, 401, "unauthorized", "请先登录");
    return 0;
}

int auth_require_admin(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return 0;
    if (!str_ieq(r->user->role, "admin")) {
        res_error(res, 403, "forbidden", "需要管理员权限");
        return 0;
    }
    return 1;
}

int auth_csrf_ok(HttpReq *r, HttpRes *res)
{
    if (!r->sess)
        return 1;
    const char *h = req_header(r, "X-CSRF-Token");
    if (!h || !*h || strlen(h) != strlen(r->sess->csrf) ||
        CRYPTO_memcmp(h, r->sess->csrf, strlen(h)) != 0) {
        res_error(res, 403, "csrf_failed", "请求校验失败，请刷新页面后重试");
        return 0;
    }
    return 1;
}

void audit_log_sys(Db *db, long long actor_id, const char *action, const char *target_type,
                   long long target_id, const char *detail_json, const char *ip)
{
    const char *actor_name = "";
    if (actor_id > 0) {
        Prep *q = db_prep(db, "SELECT username FROM users WHERE id=?");
        db_bind_int(q, 1, actor_id);
        if (q && db_step(q) == SQLITE_ROW)
            actor_name = db_col_text(q, 0);
        Prep *st = db_prep(db,
                           "INSERT INTO audit_logs(actor_id,actor_name,action,target_type,target_id,detail,ip,created_at)"
                           " VALUES(?,?,?,?,?,?,?,?)");
        db_bind_int(st, 1, actor_id);
        db_bind_text(st, 2, actor_name);
        db_bind_text(st, 3, action);
        db_bind_text(st, 4, target_type);
        db_bind_int(st, 5, target_id);
        db_bind_text(st, 6, detail_json);
        db_bind_text(st, 7, ip);
        db_bind_int(st, 8, now_s());
        db_done(st);
        db_finalize(st);
        db_finalize(q);
        return;
    }
    Prep *st = db_prep(db,
                       "INSERT INTO audit_logs(actor_id,actor_name,action,target_type,target_id,detail,ip,created_at)"
                       " VALUES(?,?,?,?,?,?,?,?)");
    db_bind_int(st, 1, actor_id);
    db_bind_text(st, 2, actor_name);
    db_bind_text(st, 3, action);
    db_bind_text(st, 4, target_type);
    db_bind_int(st, 5, target_id);
    db_bind_text(st, 6, detail_json);
    db_bind_text(st, 7, ip);
    db_bind_int(st, 8, now_s());
    db_done(st);
    db_finalize(st);
}

void audit_log(HttpReq *r, const char *action, const char *target_type, long long target_id,
               const char *detail_json)
{
    audit_log_sys(r->db, r->user ? r->user->id : 0, action, target_type, target_id,
                  detail_json, r->ip);
}

/* ------------------------------------------------------------------ */
/* handlers                                                            */
/* ------------------------------------------------------------------ */
static void h_login(HttpReq *r, HttpRes *res)
{
    if (!rate_allow("login", r->ip, 10, 60)) {
        res_error(res, 429, "rate_limited", "尝试次数过多，请稍后再试");
        return;
    }
    Json *j = req_json(r);
    if (!j) {
        res_error(res, 400, "bad_request", "请求格式错误");
        return;
    }
    const char *username = jstr(j, "username", "");
    const char *password = jstr(j, "password", "");
    Prep *st = db_prep(r->db,
                       "SELECT id, password_hash, role, status, username, created_at FROM users WHERE username=?");
    db_bind_text(st, 1, username);
    int rc = db_step(st);
    if (rc != SQLITE_ROW) {
        db_finalize(st);
        json_free(j);
        usleep(120000);
        res_error(res, 401, "invalid_credentials", "用户名或密码错误");
        return;
    }
    long long uid = db_col_int(st, 0);
    char *hash = xstrdup(db_col_text(st, 1) ? db_col_text(st, 1) : "");
    char *role = xstrdup(db_col_text(st, 2) ? db_col_text(st, 2) : "user");
    char *status = xstrdup(db_col_text(st, 3) ? db_col_text(st, 3) : "active");
    char *uname = xstrdup(db_col_text(st, 4) ? db_col_text(st, 4) : "");
    long long created = db_col_int(st, 5);
    db_finalize(st);
    if (!auth_verify_password(hash, password)) {
        free(hash);
        free(role);
        free(status);
        free(uname);
        json_free(j);
        usleep(120000);
        res_error(res, 401, "invalid_credentials", "用户名或密码错误");
        return;
    }
    free(hash);
    if (strcmp(status, "disabled") == 0) {
        free(role);
        free(status);
        free(uname);
        json_free(j);
        res_error(res, 403, "account_disabled", "账号已被禁用，请联系管理员");
        return;
    }
    char *token = rand_token(32);
    char *hash_tok = sha256_hex(token, strlen(token));
    char *csrf = rand_token(24);
    long long now = now_s();
    Prep *ins = db_prep(r->db,
                        "INSERT INTO sessions(user_id,token_hash,csrf,created_at,expires_at,last_seen,ip,user_agent)"
                        " VALUES(?,?,?,?,?,?,?,?)");
    db_bind_int(ins, 1, uid);
    db_bind_text(ins, 2, hash_tok);
    db_bind_text(ins, 3, csrf);
    db_bind_int(ins, 4, now);
    db_bind_int(ins, 5, now + g_cfg.session_ttl);
    db_bind_int(ins, 6, now);
    db_bind_text(ins, 7, r->ip);
    db_bind_text(ins, 8, req_header(r, "User-Agent"));
    int ok = db_done(ins);
    db_finalize(ins);
    if (!ok) {
        free(token);
        free(hash_tok);
        free(csrf);
        free(role);
        free(status);
        free(uname);
        json_free(j);
        res_error(res, 500, "server_error", "登录失败，请重试");
        return;
    }
    audit_log_sys(r->db, uid, "login", "user", uid, "{}", r->ip);
    auth_set_cookie(res, token, g_cfg.session_ttl);
    free(token);
    free(hash_tok);

    /* default settings row */
    Prep *s2 = db_prep(r->db, "INSERT OR IGNORE INTO user_settings(user_id,updated_at) VALUES(?,?)");
    db_bind_int(s2, 1, uid);
    db_bind_int(s2, 2, now);
    db_done(s2);
    db_finalize(s2);

    Sb b;
    sb_init(&b);
    sb_append(&b, "{\"user\":{\"id\":");
    sb_appendf(&b, "%lld,\"username\":", uid);
    sb_json_str(&b, uname);
    sb_append(&b, ",\"role\":");
    sb_json_str(&b, role);
    sb_append(&b, ",\"status\":");
    sb_json_str(&b, status);
    sb_appendf(&b, ",\"created_at\":%lld}", created);
    sb_append(&b, ",\"csrf_token\":");
    sb_json_str(&b, csrf);
    sb_append(&b, "}");
    res_ok_json(res, b.p);
    sb_free(&b);
    free(role);
    free(status);
    free(uname);
    free(csrf);
    json_free(j);
}

static void h_logout(HttpReq *r, HttpRes *res)
{
    if (r->sess) {
        Prep *st = db_prep(r->db, "DELETE FROM sessions WHERE id=?");
        db_bind_int(st, 1, r->sess->id);
        db_done(st);
        db_finalize(st);
    }
    auth_clear_cookie(res);
    res_ok_json(res, "{}");
}

static void h_me(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    Db *db = r->db;
    Sb b;
    sb_init(&b);
    sb_append(&b, "{\"user\":{\"id\":");
    sb_appendf(&b, "%lld,\"username\":", r->user->id);
    sb_json_str(&b, r->user->username);
    sb_append(&b, ",\"role\":");
    sb_json_str(&b, r->user->role);
    sb_append(&b, ",\"status\":");
    sb_json_str(&b, r->user->status);
    sb_appendf(&b, ",\"created_at\":%lld}", r->user->created_at);

    long long threshold = 3, derived = 0;
    char *theme = xstrdup("system");
    Prep *st = db_prep(db, "SELECT wrong_threshold, derived_enabled, theme FROM user_settings WHERE user_id=?");
    db_bind_int(st, 1, r->user->id);
    if (st && db_step(st) == SQLITE_ROW) {
        threshold = db_col_int(st, 0);
        derived = db_col_int(st, 1);
        free(theme);
        theme = xstrdup(db_col_text(st, 2) ? db_col_text(st, 2) : "system");
    }
    db_finalize(st);
    sb_appendf(&b, ",\"settings\":{\"wrong_threshold\":%lld,\"derived_enabled\":%s,\"theme\":",
               threshold, derived ? "true" : "false");
    sb_json_str(&b, theme);
    sb_append(&b, "}");
    free(theme);
    sb_append(&b, ",\"csrf_token\":");
    sb_json_str(&b, r->sess ? r->sess->csrf : "");
    sb_append(&b, ",\"ai_configured\":");
    AiCred cred;
    memset(&cred, 0, sizeof(cred));
    int aic = ai_effective_config(db, r->user->id, &cred);
    sb_append(&b, aic ? "true" : "false");
    ai_cred_free(&cred);

    /* active exam */
    Prep *ex = db_prep(db,
                       "SELECT id, ends_at, question_count FROM exams WHERE user_id=? AND status='in_progress'");
    db_bind_int(ex, 1, r->user->id);
    sb_append(&b, ",\"active_exam\":");
    if (ex && db_step(ex) == SQLITE_ROW) {
        long long eid = db_col_int(ex, 0);
        long long ends = db_col_int(ex, 1);
        long long cnt = db_col_int(ex, 2);
        long long remaining = ends - now_s();
        if (remaining < 0)
            remaining = 0;
        sb_appendf(&b, "{\"id\":%lld,\"ends_at\":%lld,\"remaining_sec\":%lld,\"question_count\":%lld}",
                   eid, ends, remaining, cnt);
    } else {
        sb_append(&b, "null");
    }
    db_finalize(ex);
    sb_append(&b, "}");
    res_ok_json(res, b.p);
    sb_free(&b);
}

static void h_change_password(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    Json *j = req_json(r);
    if (!j) {
        res_error(res, 400, "bad_request", "请求格式错误");
        return;
    }
    const char *oldp = jstr(j, "old_password", "");
    const char *newp = jstr(j, "new_password", "");
    if (!valid_password(newp)) {
        json_free(j);
        res_error(res, 422, "invalid_password", "新密码长度需为 8-128 个字符");
        return;
    }
    Prep *st = db_prep(r->db, "SELECT password_hash FROM users WHERE id=?");
    db_bind_int(st, 1, r->user->id);
    int rc = db_step(st);
    char *hash = rc == SQLITE_ROW ? xstrdup(db_col_text(st, 0) ? db_col_text(st, 0) : "") : NULL;
    db_finalize(st);
    if (!hash || !auth_verify_password(hash, oldp)) {
        free(hash);
        json_free(j);
        res_error(res, 403, "invalid_old_password", "当前密码不正确");
        return;
    }
    free(hash);
    char *nh = auth_hash_password(newp);
    Prep *up = db_prep(r->db, "UPDATE users SET password_hash=?, updated_at=? WHERE id=?");
    db_bind_text(up, 1, nh);
    db_bind_int(up, 2, now_s());
    db_bind_int(up, 3, r->user->id);
    int ok = db_done(up);
    db_finalize(up);
    free(nh);
    if (ok && r->sess) {
        Prep *del = db_prep(r->db, "DELETE FROM sessions WHERE user_id=? AND id<>?");
        db_bind_int(del, 1, r->user->id);
        db_bind_int(del, 2, r->sess->id);
        db_done(del);
        db_finalize(del);
    }
    if (!ok) {
        json_free(j);
        res_error(res, 500, "server_error", "密码修改失败");
        return;
    }
    audit_log(r, "password_change", "user", r->user->id, "{}");
    json_free(j);
    res_ok_json(res, "{}");
}

static void h_update_settings(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    Json *j = req_json(r);
    if (!j) {
        res_error(res, 400, "bad_request", "请求格式错误");
        return;
    }
    long long threshold = jint(j, "wrong_threshold", -1);
    int derived = jbool(j, "derived_enabled", -1);
    const char *theme = jstr(j, "theme", NULL);
    if (threshold != -1 && (threshold < 1 || threshold > 10)) {
        json_free(j);
        res_error(res, 422, "invalid_threshold", "移出错题本阈值需为 1-10");
        return;
    }
    if (theme && strcmp(theme, "light") != 0 && strcmp(theme, "dark") != 0 &&
        strcmp(theme, "system") != 0) {
        json_free(j);
        res_error(res, 422, "invalid_theme", "主题取值无效");
        return;
    }
    Prep *st = db_prep(r->db, "INSERT OR IGNORE INTO user_settings(user_id,updated_at) VALUES(?,?)");
    db_bind_int(st, 1, r->user->id);
    db_bind_int(st, 2, now_s());
    db_done(st);
    db_finalize(st);
    if (threshold != -1) {
        Prep *u = db_prep(r->db, "UPDATE user_settings SET wrong_threshold=?, updated_at=? WHERE user_id=?");
        db_bind_int(u, 1, threshold);
        db_bind_int(u, 2, now_s());
        db_bind_int(u, 3, r->user->id);
        db_done(u);
        db_finalize(u);
    }
    if (derived != -1) {
        Prep *u = db_prep(r->db, "UPDATE user_settings SET derived_enabled=?, updated_at=? WHERE user_id=?");
        db_bind_int(u, 1, derived ? 1 : 0);
        db_bind_int(u, 2, now_s());
        db_bind_int(u, 3, r->user->id);
        db_done(u);
        db_finalize(u);
    }
    if (theme) {
        Prep *u = db_prep(r->db, "UPDATE user_settings SET theme=?, updated_at=? WHERE user_id=?");
        db_bind_text(u, 1, theme);
        db_bind_int(u, 2, now_s());
        db_bind_int(u, 3, r->user->id);
        db_done(u);
        db_finalize(u);
    }
    json_free(j);
    res_ok_json(res, "{}");
}

static pthread_t g_cleanup_thread;
static volatile int g_cleanup_stop;

static void *cleanup_main(void *arg)
{
    (void)arg;
    for (;;) {
        for (int i = 0; i < 3600 && !g_cleanup_stop; i++)
            usleep(1000 * 1000);
        if (g_cleanup_stop)
            break;
        Db *db = db_acquire();
        db_execf(db, "DELETE FROM sessions WHERE expires_at<?", now_s());
        db_execf(db, "DELETE FROM ai_tasks WHERE status IN ('success','failed','cancelled')"
                     " AND created_at<?", now_s() - 90LL * 86400);
        db_execf(db, "DELETE FROM ai_logs WHERE created_at<?", now_s() - 180LL * 86400);
        db_execf(db, "DELETE FROM audit_logs WHERE created_at<?", now_s() - 365LL * 86400);
        db_execf(db, "DELETE FROM events WHERE created_at<?", now_s() - 180LL * 86400);
        db_release(db);
        log_info("housekeeping finished");
    }
    return NULL;
}

void auth_start_cleanup(void)
{
    if (pthread_create(&g_cleanup_thread, NULL, cleanup_main, NULL) != 0)
        log_warn("cannot start housekeeping thread");
}

void auth_stop_cleanup(void)
{
    g_cleanup_stop = 1;
    pthread_join(g_cleanup_thread, NULL);
}

void auth_register_routes(Router *rt)
{
    router_add(rt, "POST", "/api/auth/login", h_login);
    router_add(rt, "POST", "/api/auth/logout", h_logout);
    router_add(rt, "GET", "/api/auth/me", h_me);
    router_add(rt, "POST", "/api/auth/password", h_change_password);
    router_add(rt, "PATCH", "/api/me/settings", h_update_settings);
}
