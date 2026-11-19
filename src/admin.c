#include "qb.h"

#include <ctype.h>
#include <openssl/crypto.h>
#include <unistd.h>

static int valid_username(const char *u)
{
    size_t n = strlen(u ? u : "");
    if (n < 2 || n > 32)
        return 0;
    for (size_t i = 0; i < n; i++) {
        char c = u[i];
        if (!(isalnum((unsigned char)c) || c == '_' || c == '-' || c == '.'))
            return 0;
    }
    return 1;
}

static int valid_password(const char *p)
{
    size_t n = strlen(p ? p : "");
    return n >= 8 && n <= 128;
}

/* ------------------------------------------------------------------ */
/* users                                                               */
/* ------------------------------------------------------------------ */
static void h_users_list(HttpReq *r, HttpRes *res)
{
    if (!auth_require_admin(r, res))
        return;
    char *q = qget(r, "q");
    long long page = 1, size = 20;
    char *ps = qget(r, "page");
    char *ss = qget(r, "page_size");
    if (ps)
        str_to_ll(ps, &page);
    if (ss)
        str_to_ll(ss, &size);
    free(ps);
    free(ss);
    if (page < 1)
        page = 1;
    if (size < 1 || size > 100)
        size = 20;

    Sb sql;
    sb_init(&sql);
    sb_append(&sql,
              "SELECT u.id,u.username,u.role,u.status,u.created_at,"
              " (SELECT COUNT(*) FROM banks b WHERE b.user_id=u.id),"
              " (SELECT COUNT(*) FROM questions q WHERE q.user_id=u.id),"
              " (SELECT COUNT(*) FROM attempts a WHERE a.user_id=u.id),"
              " (SELECT COUNT(*) FROM wrong_entries w WHERE w.user_id=u.id AND w.active=1)"
              " FROM users u");
    if (q && *q) {
        char *esc = db_escape(q);
        char *pat = xasprintf("'%%'||%s||'%%'", esc);
        sb_appendf(&sql, " WHERE u.username LIKE %s", pat);
        free(pat);
        free(esc);
    }
    sb_appendf(&sql, " ORDER BY u.id ASC LIMIT %lld OFFSET %lld", size, (page - 1) * size);
    Prep *st = db_prep(r->db, sql.p);
    sb_free(&sql);
    Sb items;
    sb_init(&items);
    while (st && db_step(st) == SQLITE_ROW) {
        if (items.len)
            sb_putc(&items, ',');
        sb_appendf(&items, "{\"id\":%lld,\"username\":", db_col_int(st, 0));
        sb_json_str(&items, db_col_text(st, 1));
        sb_append(&items, ",\"role\":");
        sb_json_str(&items, db_col_text(st, 2));
        sb_append(&items, ",\"status\":");
        sb_json_str(&items, db_col_text(st, 3));
        sb_appendf(&items, ",\"created_at\":%lld,\"bank_count\":%lld,\"question_count\":%lld,"
                           "\"attempt_count\":%lld,\"wrong_count\":%lld}",
                   db_col_int(st, 4), db_col_int(st, 5), db_col_int(st, 6), db_col_int(st, 7),
                   db_col_int(st, 8));
    }
    db_finalize(st);
    long long total = 0;
    Prep *c = db_prep(r->db, "SELECT COUNT(*) FROM users");
    if (c && db_step(c) == SQLITE_ROW)
        total = db_col_int(c, 0);
    db_finalize(c);
    Sb b;
    sb_init(&b);
    sb_appendf(&b, "{\"total\":%lld,\"page\":%lld,\"items\":[", total, page);
    if (items.p)
        sb_append(&b, items.p);
    sb_append(&b, "]}");
    sb_free(&items);
    res_ok_json(res, b.p);
    sb_free(&b);
    free(q);
}

static void h_user_create(HttpReq *r, HttpRes *res)
{
    if (!auth_require_admin(r, res))
        return;
    Json *j = req_json(r);
    if (!j) {
        res_error(res, 400, "bad_request", "请求格式错误");
        return;
    }
    const char *username = jstr(j, "username", "");
    const char *password = jstr(j, "password", "");
    const char *role = jstr(j, "role", "user");
    if (!valid_username(username)) {
        json_free(j);
        res_error(res, 422, "invalid_username", "用户名需为 2-32 位字母、数字或 _ - .");
        return;
    }
    if (!valid_password(password)) {
        json_free(j);
        res_error(res, 422, "invalid_password", "密码长度需为 8-128 个字符");
        return;
    }
    if (strcmp(role, "admin") != 0 && strcmp(role, "user") != 0) {
        json_free(j);
        res_error(res, 422, "invalid_role", "角色无效");
        return;
    }
    char *uname = xstrdup(username);
    char *role_c = xstrdup(role);
    char *hash = auth_hash_password(password);
    Prep *st = db_prep(r->db,
                       "INSERT INTO users(username,password_hash,role,status,created_at,updated_at)"
                       " VALUES(?,?,?,'active',?,?)");
    db_bind_text(st, 1, uname);
    db_bind_text(st, 2, hash);
    db_bind_text(st, 3, role_c);
    db_bind_int(st, 4, now_s());
    db_bind_int(st, 5, now_s());
    int ok = db_done(st);
    db_finalize(st);
    free(hash);
    if (!ok) {
        free(uname);
        free(role_c);
        json_free(j);
        res_error(res, 409, "duplicate_username", "用户名已存在");
        return;
    }
    long long id = db_lastid(r->db);
    Prep *s = db_prep(r->db, "INSERT OR IGNORE INTO user_settings(user_id,updated_at) VALUES(?,?)");
    db_bind_int(s, 1, id);
    db_bind_int(s, 2, now_s());
    db_done(s);
    db_finalize(s);
    audit_log(r, "user_create", "user", id, "{}");
    json_free(j);
    Sb b;
    sb_init(&b);
    sb_appendf(&b, "{\"id\":%lld,\"username\":", id);
    sb_json_str(&b, uname);
    sb_append(&b, ",\"role\":");
    sb_json_str(&b, role_c);
    sb_append(&b, "}");
    res_ok_json(res, b.p);
    sb_free(&b);
    free(uname);
    free(role_c);
}

static void h_user_update(HttpReq *r, HttpRes *res)
{
    if (!auth_require_admin(r, res))
        return;
    long long id = 0;
    str_to_ll(r->params[0], &id);
    Json *j = req_json(r);
    if (!j) {
        res_error(res, 400, "bad_request", "请求格式错误");
        return;
    }
    Prep *chk = db_prep(r->db, "SELECT role,status FROM users WHERE id=?");
    db_bind_int(chk, 1, id);
    if (!chk || db_step(chk) != SQLITE_ROW) {
        db_finalize(chk);
        json_free(j);
        res_error(res, 404, "not_found", "用户不存在");
        return;
    }
    char *role = xstrdup(db_col_text(chk, 0) ? db_col_text(chk, 0) : "user");
    db_finalize(chk);

    const char *status = jstr(j, "status", NULL);
    const char *password = jstr(j, "password", NULL);
    if (status && strcmp(status, "active") != 0 && strcmp(status, "disabled") != 0) {
        free(role);
        json_free(j);
        res_error(res, 422, "invalid_status", "状态无效");
        return;
    }
    if (status && strcmp(status, "disabled") == 0 && id == r->user->id) {
        free(role);
        json_free(j);
        res_error(res, 422, "self_action", "不能禁用自己的账号");
        return;
    }
    if (password && !valid_password(password)) {
        free(role);
        json_free(j);
        res_error(res, 422, "invalid_password", "密码长度需为 8-128 个字符");
        return;
    }
    int changed = 0;
    if (status) {
        Prep *st = db_prep(r->db, "UPDATE users SET status=?, updated_at=? WHERE id=?");
        db_bind_text(st, 1, status);
        db_bind_int(st, 2, now_s());
        db_bind_int(st, 3, id);
        db_done(st);
        db_finalize(st);
        changed = 1;
        if (strcmp(status, "disabled") == 0) {
            Prep *del = db_prep(r->db, "DELETE FROM sessions WHERE user_id=?");
            db_bind_int(del, 1, id);
            db_done(del);
            db_finalize(del);
        }
        audit_log(r, "user_status", "user", id,
                  strcmp(status, "disabled") == 0 ? "{\"status\":\"disabled\"}"
                                                  : "{\"status\":\"active\"}");
    }
    if (password) {
        char *hash = auth_hash_password(password);
        Prep *st = db_prep(r->db, "UPDATE users SET password_hash=?, updated_at=? WHERE id=?");
        db_bind_text(st, 1, hash);
        db_bind_int(st, 2, now_s());
        db_bind_int(st, 3, id);
        db_done(st);
        db_finalize(st);
        free(hash);
        Prep *del = db_prep(r->db, "DELETE FROM sessions WHERE user_id=?");
        db_bind_int(del, 1, id);
        db_done(del);
        db_finalize(del);
        changed = 1;
        audit_log(r, "user_password_reset", "user", id, "{}");
    }
    free(role);
    json_free(j);
    if (!changed) {
        res_error(res, 422, "nothing_to_update", "没有需要更新的字段");
        return;
    }
    res_ok_json(res, "{}");
}

static void h_user_delete(HttpReq *r, HttpRes *res)
{
    if (!auth_require_admin(r, res))
        return;
    long long id = 0;
    str_to_ll(r->params[0], &id);
    if (id == r->user->id) {
        res_error(res, 422, "self_action", "不能删除自己的账号");
        return;
    }
    Json *j = req_json(r);
    if (!j || !jbool(j, "confirm", 0)) {
        json_free(j);
        res_error(res, 400, "confirm_required", "删除用户需要确认操作");
        return;
    }
    json_free(j);
    Prep *chk = db_prep(r->db, "SELECT role FROM users WHERE id=?");
    db_bind_int(chk, 1, id);
    if (!chk || db_step(chk) != SQLITE_ROW) {
        db_finalize(chk);
        res_error(res, 404, "not_found", "用户不存在");
        return;
    }
    char *role = xstrdup(db_col_text(chk, 0) ? db_col_text(chk, 0) : "user");
    db_finalize(chk);
    if (strcmp(role, "admin") == 0) {
        Prep *ac = db_prep(r->db, "SELECT COUNT(*) FROM users WHERE role='admin' AND id<>?");
        db_bind_int(ac, 1, id);
        long long admins = 0;
        if (ac && db_step(ac) == SQLITE_ROW)
            admins = db_col_int(ac, 0);
        db_finalize(ac);
        if (admins == 0) {
            free(role);
            res_error(res, 422, "last_admin", "不能删除唯一的管理员账号");
            return;
        }
    }
    free(role);
    /* remove retained upload files */
    Prep *up = db_prep(r->db, "SELECT stored_path FROM uploads WHERE user_id=? AND stored_path IS NOT NULL");
    db_bind_int(up, 1, id);
    while (up && db_step(up) == SQLITE_ROW) {
        const char *p = db_col_text(up, 0);
        if (p && *p)
            file_remove(p);
    }
    db_finalize(up);
    if (db_begin(r->db) != 0) {
        res_error(res, 500, "server_error", "删除失败");
        return;
    }
    user_delete_cascade(r->db, id);
    audit_log(r, "user_delete", "user", id, "{}");
    db_commit(r->db);
    res_ok_json(res, "{}");
}

static void h_user_ai_config(HttpReq *r, HttpRes *res)
{
    if (!auth_require_admin(r, res))
        return;
    long long id = 0;
    str_to_ll(r->params[0], &id);
    Json *j = req_json(r);
    if (!j) {
        res_error(res, 400, "bad_request", "请求格式错误");
        return;
    }
    const char *base_url = jstr(j, "base_url", NULL);
    const char *model = jstr(j, "model", NULL);
    const char *api_key = jstr(j, "api_key", NULL);
    int enabled = jbool(j, "enabled", 1);
    int force = jbool(j, "force", 0);
    if (!base_url || !*base_url || !model || !*model) {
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
    Prep *chk = db_prep(r->db, "SELECT 1 FROM users WHERE id=?");
    db_bind_int(chk, 1, id);
    int exists = chk && db_step(chk) == SQLITE_ROW;
    db_finalize(chk);
    if (!exists) {
        json_free(j);
        res_error(res, 404, "not_found", "用户不存在");
        return;
    }
    char *enc = (api_key && *api_key) ? crypto_encrypt(api_key) : NULL;
    if (!enc) {
        Prep *old = db_prep(r->db, "SELECT api_key_enc FROM ai_configs WHERE user_id=? AND scope='admin'");
        db_bind_int(old, 1, id);
        if (old && db_step(old) == SQLITE_ROW) {
            const char *oe = db_col_text(old, 0);
            if (oe && *oe)
                enc = xstrdup(oe);
        }
        db_finalize(old);
    }
    if (db_begin(r->db) != 0) {
        free(enc);
        json_free(j);
        res_error(res, 500, "server_error", "保存失败");
        return;
    }
    Prep *st = db_prep(r->db,
                       "INSERT INTO ai_configs(user_id,scope,base_url,model,api_key_enc,enabled,"
                       " updated_at,updated_by) VALUES(?,'admin',?,?,?,?,?,?)"
                       " ON CONFLICT(user_id,scope) DO UPDATE SET base_url=excluded.base_url,"
                       " model=excluded.model, api_key_enc=excluded.api_key_enc,"
                       " enabled=excluded.enabled, updated_at=excluded.updated_at,"
                       " updated_by=excluded.updated_by");
    db_bind_int(st, 1, id);
    db_bind_text(st, 2, base_url);
    db_bind_text(st, 3, model);
    db_bind_text(st, 4, enc);
    db_bind_int(st, 5, enabled ? 1 : 0);
    db_bind_int(st, 6, now_s());
    db_bind_int(st, 7, r->user->id);
    db_done(st);
    db_finalize(st);
    free(enc);
    if (force) {
        Prep *del = db_prep(r->db, "DELETE FROM ai_configs WHERE user_id=? AND scope='user'");
        db_bind_int(del, 1, id);
        db_done(del);
        db_finalize(del);
    }
    audit_log(r, "admin_ai_config", "user", id, force ? "{\"force\":true}" : "{\"force\":false}");
    db_commit(r->db);
    json_free(j);
    res_ok_json(res, "{\"saved\":true}");
}

/* ------------------------------------------------------------------ */
/* logs / tasks / events / audit                                       */
/* ------------------------------------------------------------------ */
static void h_ai_logs(HttpReq *r, HttpRes *res)
{
    if (!auth_require_admin(r, res))
        return;
    long long page = 1, size = 30;
    char *ps = qget(r, "page");
    char *ss = qget(r, "page_size");
    char *uid = qget(r, "user_id");
    char *kind = qget(r, "kind");
    char *success = qget(r, "success");
    if (ps)
        str_to_ll(ps, &page);
    if (ss)
        str_to_ll(ss, &size);
    if (page < 1)
        page = 1;
    if (size < 1 || size > 200)
        size = 30;
    Sb where;
    sb_init(&where);
    sb_append(&where, " WHERE 1=1");
    if (uid && *uid) {
        long long u = 0;
        str_to_ll(uid, &u);
        sb_appendf(&where, " AND l.user_id=%lld", u);
    }
    if (kind && *kind) {
        char *esc = db_escape(kind);
        sb_appendf(&where, " AND l.kind=%s", esc);
        free(esc);
    }
    if (success && *success)
        sb_appendf(&where, " AND l.success=%d", strcmp(success, "1") == 0 ? 1 : 0);
    Sb sql;
    sb_init(&sql);
    sb_appendf(&sql,
               "SELECT l.id,l.user_id,u.username,l.kind,l.model,l.duration_ms,l.success,"
               " l.status_code,l.error,l.created_at FROM ai_logs l"
               " LEFT JOIN users u ON u.id=l.user_id");
    sb_append(&sql, where.p);
    sb_appendf(&sql, " ORDER BY l.id DESC LIMIT %lld OFFSET %lld", size, (page - 1) * size);
    Prep *st = db_prep(r->db, sql.p);
    sb_free(&sql);
    Sb items;
    sb_init(&items);
    while (st && db_step(st) == SQLITE_ROW) {
        if (items.len)
            sb_putc(&items, ',');
        sb_appendf(&items, "{\"id\":%lld,\"user_id\":%lld,\"username\":", db_col_int(st, 0),
                   db_col_int(st, 1));
        sb_json_str(&items, db_col_text(st, 2) ? db_col_text(st, 2) : "");
        sb_append(&items, ",\"kind\":");
        sb_json_str(&items, db_col_text(st, 3));
        sb_append(&items, ",\"model\":");
        sb_json_str(&items, db_col_text(st, 4) ? db_col_text(st, 4) : "");
        sb_appendf(&items, ",\"duration_ms\":%lld,\"success\":%s,\"status_code\":%lld,\"error\":",
                   db_col_int(st, 5), db_col_int(st, 6) ? "true" : "false", db_col_int(st, 7));
        if (db_col_is_null(st, 8))
            sb_append(&items, "null");
        else
            sb_json_str(&items, db_col_text(st, 8));
        sb_appendf(&items, ",\"created_at\":%lld}", db_col_int(st, 9));
    }
    db_finalize(st);
    Sb b;
    sb_init(&b);
    sb_append(&b, "{\"items\":[");
    if (items.p)
        sb_append(&b, items.p);
    sb_append(&b, "]}");
    sb_free(&items);
    sb_free(&where);
    res_ok_json(res, b.p);
    sb_free(&b);
    free(ps);
    free(ss);
    free(uid);
    free(kind);
    free(success);
}

static void h_ai_tasks(HttpReq *r, HttpRes *res)
{
    if (!auth_require_admin(r, res))
        return;
    long long page = 1, size = 30;
    char *ps = qget(r, "page");
    char *ss = qget(r, "page_size");
    if (ps)
        str_to_ll(ps, &page);
    if (ss)
        str_to_ll(ss, &size);
    free(ps);
    free(ss);
    if (page < 1)
        page = 1;
    if (size < 1 || size > 200)
        size = 30;
    Prep *st = db_prep(r->db,
                       "SELECT t.id,t.user_id,u.username,t.kind,t.status,t.progress,t.total,"
                       " t.error,t.created_at,t.finished_at,t.confirmed FROM ai_tasks t"
                       " LEFT JOIN users u ON u.id=t.user_id ORDER BY t.id DESC LIMIT ? OFFSET ?");
    db_bind_int(st, 1, size);
    db_bind_int(st, 2, (page - 1) * size);
    Sb b;
    sb_init(&b);
    sb_append(&b, "{\"items\":[");
    int first = 1;
    while (st && db_step(st) == SQLITE_ROW) {
        if (!first)
            sb_putc(&b, ',');
        first = 0;
        sb_appendf(&b, "{\"id\":%lld,\"user_id\":%lld,\"username\":", db_col_int(st, 0),
                   db_col_int(st, 1));
        sb_json_str(&b, db_col_text(st, 2) ? db_col_text(st, 2) : "");
        sb_append(&b, ",\"kind\":");
        sb_json_str(&b, db_col_text(st, 3));
        sb_append(&b, ",\"status\":");
        sb_json_str(&b, db_col_text(st, 4));
        sb_appendf(&b, ",\"progress\":%lld,\"total\":%lld,\"error\":", db_col_int(st, 5),
                   db_col_int(st, 6));
        if (db_col_is_null(st, 7))
            sb_append(&b, "null");
        else
            sb_json_str(&b, db_col_text(st, 7));
        sb_appendf(&b, ",\"created_at\":%lld,\"finished_at\":", db_col_int(st, 8));
        if (db_col_is_null(st, 9))
            sb_append(&b, "null");
        else
            sb_appendf(&b, "%lld", db_col_int(st, 9));
        sb_appendf(&b, ",\"confirmed\":%s}", db_col_int(st, 10) ? "true" : "false");
    }
    db_finalize(st);
    sb_append(&b, "]}");
    res_ok_json(res, b.p);
    sb_free(&b);
}

static void h_events(HttpReq *r, HttpRes *res)
{
    if (!auth_require_admin(r, res))
        return;
    long long page = 1, size = 30;
    char *ps = qget(r, "page");
    char *ss = qget(r, "page_size");
    if (ps)
        str_to_ll(ps, &page);
    if (ss)
        str_to_ll(ss, &size);
    free(ps);
    free(ss);
    if (page < 1)
        page = 1;
    if (size < 1 || size > 200)
        size = 30;
    Prep *st = db_prep(r->db,
                       "SELECT id,level,source,message,detail,created_at FROM events"
                       " ORDER BY id DESC LIMIT ? OFFSET ?");
    db_bind_int(st, 1, size);
    db_bind_int(st, 2, (page - 1) * size);
    Sb b;
    sb_init(&b);
    sb_append(&b, "{\"items\":[");
    int first = 1;
    while (st && db_step(st) == SQLITE_ROW) {
        if (!first)
            sb_putc(&b, ',');
        first = 0;
        sb_appendf(&b, "{\"id\":%lld,\"level\":", db_col_int(st, 0));
        sb_json_str(&b, db_col_text(st, 1));
        sb_append(&b, ",\"source\":");
        sb_json_str(&b, db_col_text(st, 2));
        sb_append(&b, ",\"message\":");
        sb_json_str(&b, db_col_text(st, 3));
        sb_append(&b, ",\"detail\":");
        sb_json_str(&b, db_col_text(st, 4) ? db_col_text(st, 4) : "");
        sb_appendf(&b, ",\"created_at\":%lld}", db_col_int(st, 5));
    }
    db_finalize(st);
    sb_append(&b, "]}");
    res_ok_json(res, b.p);
    sb_free(&b);
}

static void h_audit_logs(HttpReq *r, HttpRes *res)
{
    if (!auth_require_admin(r, res))
        return;
    long long page = 1, size = 50;
    char *ps = qget(r, "page");
    char *ss = qget(r, "page_size");
    if (ps)
        str_to_ll(ps, &page);
    if (ss)
        str_to_ll(ss, &size);
    free(ps);
    free(ss);
    if (page < 1)
        page = 1;
    if (size < 1 || size > 200)
        size = 50;
    Prep *st = db_prep(r->db,
                       "SELECT id,actor_id,actor_name,action,target_type,target_id,detail,ip,created_at"
                       " FROM audit_logs ORDER BY id DESC LIMIT ? OFFSET ?");
    db_bind_int(st, 1, size);
    db_bind_int(st, 2, (page - 1) * size);
    Sb b;
    sb_init(&b);
    sb_append(&b, "{\"items\":[");
    int first = 1;
    while (st && db_step(st) == SQLITE_ROW) {
        if (!first)
            sb_putc(&b, ',');
        first = 0;
        sb_appendf(&b, "{\"id\":%lld,\"actor_id\":%lld,\"actor_name\":", db_col_int(st, 0),
                   db_col_int(st, 1));
        sb_json_str(&b, db_col_text(st, 2) ? db_col_text(st, 2) : "");
        sb_append(&b, ",\"action\":");
        sb_json_str(&b, db_col_text(st, 3));
        sb_append(&b, ",\"target_type\":");
        sb_json_str(&b, db_col_text(st, 4) ? db_col_text(st, 4) : "");
        sb_appendf(&b, ",\"target_id\":%lld,\"detail\":", db_col_int(st, 5));
        sb_json_str(&b, db_col_text(st, 6) ? db_col_text(st, 6) : "");
        sb_append(&b, ",\"ip\":");
        sb_json_str(&b, db_col_text(st, 7) ? db_col_text(st, 7) : "");
        sb_appendf(&b, ",\"created_at\":%lld}", db_col_int(st, 8));
    }
    db_finalize(st);
    sb_append(&b, "]}");
    res_ok_json(res, b.p);
    sb_free(&b);
}

/* ------------------------------------------------------------------ */
/* business data export                                                */
/* ------------------------------------------------------------------ */
static void export_table(Db *db, Sb *b, const char *name, const char *sql, int cols)
{
    Prep *st = db_prep(db, sql);
    sb_json_key(b, name);
    sb_append(b, "[");
    int first = 1;
    while (st && db_step(st) == SQLITE_ROW) {
        if (!first)
            sb_putc(b, ',');
        first = 0;
        sb_putc(b, '{');
        for (int i = 0; i < cols; i++) {
            if (i)
                sb_putc(b, ',');
            const char *cn = sqlite3_column_name(st, i);
            sb_json_key(b, cn);
            int t = sqlite3_column_type(st, i);
            if (t == SQLITE_NULL) {
                sb_append(b, "null");
            } else if (t == SQLITE_INTEGER) {
                sb_appendf(b, "%lld", db_col_int(st, i));
            } else if (t == SQLITE_FLOAT) {
                sb_appendf(b, "%.6f", sqlite3_column_double(st, i));
            } else {
                sb_json_str(b, db_col_text(st, i));
            }
        }
        sb_putc(b, '}');
    }
    db_finalize(st);
    sb_append(b, "]");
}

static void h_export(HttpReq *r, HttpRes *res)
{
    if (!auth_require_admin(r, res))
        return;
    Db *db = r->db;
    Sb b;
    sb_init(&b);
    sb_append(&b, "{");
    sb_appendf(&b, "\"exported_at\":%lld,", now_s());
    sb_appendf(&b, "\"app\":\"qbank\",\"version\":\"" QB_VERSION "\",");
    export_table(db, &b, "users",
                 "SELECT id,username,role,status,created_at,updated_at FROM users", 6);
    sb_putc(&b, ',');
    export_table(db, &b, "user_settings",
                 "SELECT user_id,wrong_threshold,derived_enabled,theme,updated_at FROM user_settings", 5);
    sb_putc(&b, ',');
    export_table(db, &b, "ai_configs",
                 "SELECT user_id,scope,base_url,model,enabled,updated_at FROM ai_configs"
                 " ORDER BY user_id,scope", 6);
    sb_putc(&b, ',');
    export_table(db, &b, "banks",
                 "SELECT id,user_id,name,description,kind,created_at,updated_at FROM banks", 7);
    sb_putc(&b, ',');
    export_table(db, &b, "questions",
                 "SELECT id,bank_id,user_id,type,stem,options,answer,explanation,knowledge_points,"
                 "source_type,origin_question_id,grading_criteria,case_sensitive,created_at,updated_at"
                 " FROM questions", 15);
    sb_putc(&b, ',');
    export_table(db, &b, "attempts",
                 "SELECT id,user_id,question_id,bank_id,exam_id,practice_session_id,answer,"
                 "is_correct,graded_by,created_at FROM attempts", 10);
    sb_putc(&b, ',');
    export_table(db, &b, "wrong_entries",
                 "SELECT id,user_id,question_id,kind,wrong_count,last_wrong_at,streak_correct,"
                 "mastered,active,created_at,updated_at FROM wrong_entries", 11);
    sb_putc(&b, ',');
    export_table(db, &b, "origin_derived_stats",
                 "SELECT user_id,origin_id,correct_total,wrong_total,mastered,updated_at"
                 " FROM origin_derived_stats", 6);
    sb_putc(&b, ',');
    export_table(db, &b, "exams",
                 "SELECT id,user_id,bank_id,question_count,duration_sec,started_at,ends_at,"
                 "submitted_at,auto_submitted,status,correct_count,total FROM exams", 12);
    sb_putc(&b, ',');
    export_table(db, &b, "exam_items",
                 "SELECT id,exam_id,question_id,position,snapshot,answer,is_correct,answered_at"
                 " FROM exam_items", 8);
    sb_putc(&b, ',');
    export_table(db, &b, "appeals",
                 "SELECT id,user_id,question_id,attempt_id,reason,status,resolution,handled_by,"
                 "handled_at,created_at FROM appeals", 10);
    sb_putc(&b, ',');
    export_table(db, &b, "ai_tasks",
                 "SELECT id,user_id,kind,status,progress,total,error,confirmed,created_at,finished_at"
                 " FROM ai_tasks", 10);
    sb_putc(&b, ',');
    export_table(db, &b, "ai_logs",
                 "SELECT id,user_id,kind,model,duration_ms,success,status_code,error,created_at"
                 " FROM ai_logs", 9);
    sb_putc(&b, ',');
    export_table(db, &b, "audit_logs",
                 "SELECT id,actor_id,actor_name,action,target_type,target_id,detail,ip,created_at"
                 " FROM audit_logs", 9);
    sb_putc(&b, ',');
    export_table(db, &b, "backups",
                 "SELECT id,filename,size,sha256,kind,status,created_at FROM backups", 7);
    sb_append(&b, "}");
    audit_log(r, "data_export", "system", 0, "{\"format\":\"json\"}");
    char *fname = xasprintf("qbank-export-%lld.json", now_s());
    char *hdr = xasprintf("Content-Disposition: attachment; filename=\"%s\"", fname);
    res_add_header(res, hdr);
    res_add_header(res, "Cache-Control: no-store");
    free(hdr);
    free(fname);
    res_json_sb(res, 200, &b);
}

void admin_register_routes(Router *rt)
{
    router_add(rt, "GET", "/api/admin/users", h_users_list);
    router_add(rt, "POST", "/api/admin/users", h_user_create);
    router_add(rt, "PATCH", "/api/admin/users/:id", h_user_update);
    router_add(rt, "DELETE", "/api/admin/users/:id", h_user_delete);
    router_add(rt, "POST", "/api/admin/users/:id/ai-config", h_user_ai_config);
    router_add(rt, "GET", "/api/admin/ai-logs", h_ai_logs);
    router_add(rt, "GET", "/api/admin/ai-tasks", h_ai_tasks);
    router_add(rt, "GET", "/api/admin/events", h_events);
    router_add(rt, "GET", "/api/admin/audit-logs", h_audit_logs);
    router_add(rt, "GET", "/api/admin/export", h_export);
}
