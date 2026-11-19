#include "qb.h"

static void h_appeal_create(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    Json *j = req_json(r);
    if (!j) {
        res_error(res, 400, "bad_request", "请求格式错误");
        return;
    }
    long long attempt_id = jint(j, "attempt_id", 0);
    const char *reason = jstr(j, "reason", "");
    if (!attempt_id || !*reason || strlen(reason) > 2000) {
        json_free(j);
        res_error(res, 422, "invalid_appeal", "请填写 1-2000 字符的申诉理由");
        return;
    }
    Prep *st = db_prep(r->db,
                       "SELECT user_id,question_id,is_correct,graded_by FROM attempts WHERE id=?");
    db_bind_int(st, 1, attempt_id);
    if (!st || db_step(st) != SQLITE_ROW) {
        db_finalize(st);
        json_free(j);
        res_error(res, 404, "not_found", "答题记录不存在");
        return;
    }
    long long owner = db_col_int(st, 0);
    long long qid = db_col_int(st, 1);
    long long is_correct = db_col_int(st, 2);
    const char *graded_by = db_col_text(st, 3);
    char *gb = xstrdup(graded_by ? graded_by : "");
    db_finalize(st);
    if (owner != r->user->id) {
        free(gb);
        json_free(j);
        res_error(res, 404, "not_found", "答题记录不存在");
        return;
    }
    Prep *q = db_prep(r->db, "SELECT type FROM questions WHERE id=?");
    db_bind_int(q, 1, qid);
    char *qtype = NULL;
    if (q && db_step(q) == SQLITE_ROW)
        qtype = xstrdup(db_col_text(q, 0) ? db_col_text(q, 0) : "");
    db_finalize(q);
    if (!qtype || strcmp(qtype, "short") != 0) {
        free(qtype);
        free(gb);
        json_free(j);
        res_error(res, 422, "not_appealable", "只有简答题 AI 评分结果可以申诉");
        return;
    }
    if (is_correct) {
        free(qtype);
        free(gb);
        json_free(j);
        res_error(res, 422, "not_appealable", "该记录已判定为正确，无需申诉");
        return;
    }
    Prep *dup = db_prep(r->db,
                        "SELECT COUNT(*) FROM appeals WHERE attempt_id=? AND status='pending'");
    db_bind_int(dup, 1, attempt_id);
    long long pend = 0;
    if (dup && db_step(dup) == SQLITE_ROW)
        pend = db_col_int(dup, 0);
    db_finalize(dup);
    if (pend > 0) {
        free(qtype);
        free(gb);
        json_free(j);
        res_error(res, 409, "duplicate_appeal", "该答题记录已有待处理的申诉");
        return;
    }
    Prep *ins = db_prep(r->db,
                        "INSERT INTO appeals(user_id,question_id,attempt_id,reason,status,created_at)"
                        " VALUES(?,?,?,?,'pending',?)");
    db_bind_int(ins, 1, r->user->id);
    db_bind_int(ins, 2, qid);
    db_bind_int(ins, 3, attempt_id);
    db_bind_text(ins, 4, reason);
    db_bind_int(ins, 5, now_s());
    int ok = db_done(ins);
    db_finalize(ins);
    free(qtype);
    free(gb);
    json_free(j);
    if (!ok) {
        res_error(res, 500, "server_error", "提交申诉失败");
        return;
    }
    long long id = db_lastid(r->db);
    audit_log(r, "appeal_create", "appeal", id, "{}");
    Sb b;
    sb_init(&b);
    sb_appendf(&b, "{\"id\":%lld,\"status\":\"pending\"}", id);
    res_ok_json(res, b.p);
    sb_free(&b);
}

static void h_appeals_list(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    char *status = qget(r, "status");
    Sb sql;
    sb_init(&sql);
    sb_append(&sql,
              "SELECT a.id,a.question_id,a.attempt_id,a.reason,a.status,a.resolution,a.created_at,"
              " a.handled_at,q.stem FROM appeals a LEFT JOIN questions q ON q.id=a.question_id"
              " WHERE a.user_id=?");
    if (status && *status && strcmp(status, "all") != 0)
        sb_appendf(&sql, " AND a.status='%s'", strcmp(status, "accepted") == 0 ? "accepted" :
                                              strcmp(status, "rejected") == 0 ? "rejected" : "pending");
    sb_append(&sql, " ORDER BY a.id DESC LIMIT 100");
    Prep *st = db_prep(r->db, sql.p);
    sb_free(&sql);
    db_bind_int(st, 1, r->user->id);
    Sb b;
    sb_init(&b);
    sb_append(&b, "{\"items\":[");
    int first = 1;
    while (st && db_step(st) == SQLITE_ROW) {
        if (!first)
            sb_putc(&b, ',');
        first = 0;
        sb_appendf(&b, "{\"id\":%lld,\"question_id\":%lld,\"attempt_id\":%lld,\"reason\":",
                   db_col_int(st, 0), db_col_int(st, 1), db_col_int(st, 2));
        sb_json_str(&b, db_col_text(st, 3));
        sb_append(&b, ",\"status\":");
        sb_json_str(&b, db_col_text(st, 4));
        sb_append(&b, ",\"resolution\":");
        sb_json_str(&b, db_col_text(st, 5));
        sb_appendf(&b, ",\"created_at\":%lld,\"handled_at\":", db_col_int(st, 6));
        if (db_col_is_null(st, 7))
            sb_append(&b, "null");
        else
            sb_appendf(&b, "%lld", db_col_int(st, 7));
        sb_append(&b, ",\"question_stem\":");
        sb_json_str(&b, db_col_text(st, 8) ? db_col_text(st, 8) : "");
        sb_append(&b, "}");
    }
    db_finalize(st);
    sb_append(&b, "]}");
    res_ok_json(res, b.p);
    sb_free(&b);
    free(status);
}

/* ------------------------------------------------------------------ */
/* admin                                                               */
/* ------------------------------------------------------------------ */
static int count_pending_appeals(Db *db, long long *out)
{
    Prep *st = db_prep(db, "SELECT COUNT(*) FROM appeals WHERE status='pending'");
    *out = 0;
    if (st && db_step(st) == SQLITE_ROW)
        *out = db_col_int(st, 0);
    db_finalize(st);
    return 0;
}

static void h_admin_appeals(HttpReq *r, HttpRes *res)
{
    if (!auth_require_admin(r, res))
        return;
    char *status = qget(r, "status");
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
    const char *st_filter = "pending";
    if (status && strcmp(status, "accepted") == 0)
        st_filter = "accepted";
    else if (status && strcmp(status, "rejected") == 0)
        st_filter = "rejected";
    else if (status && strcmp(status, "all") == 0)
        st_filter = NULL;

    Sb sql;
    sb_init(&sql);
    sb_append(&sql,
              "SELECT a.id,a.user_id,u.username,a.question_id,a.attempt_id,a.reason,a.status,"
              " a.resolution,a.created_at,a.handled_at,q.stem"
              " FROM appeals a JOIN users u ON u.id=a.user_id"
              " LEFT JOIN questions q ON q.id=a.question_id");
    if (st_filter)
        sb_appendf(&sql, " WHERE a.status='%s'", st_filter);
    sb_appendf(&sql, " ORDER BY a.id DESC LIMIT %lld OFFSET %lld", size, (page - 1) * size);
    Prep *st = db_prep(r->db, sql.p);
    sb_free(&sql);

    Sb items;
    sb_init(&items);
    while (st && db_step(st) == SQLITE_ROW) {
        if (items.len)
            sb_putc(&items, ',');
        sb_appendf(&items, "{\"id\":%lld,\"user_id\":%lld,\"username\":", db_col_int(st, 0),
                   db_col_int(st, 1));
        sb_json_str(&items, db_col_text(st, 2));
        sb_appendf(&items, ",\"question_id\":%lld,\"attempt_id\":%lld,\"reason\":",
                   db_col_int(st, 3), db_col_int(st, 4));
        sb_json_str(&items, db_col_text(st, 5));
        sb_append(&items, ",\"status\":");
        sb_json_str(&items, db_col_text(st, 6));
        sb_append(&items, ",\"resolution\":");
        sb_json_str(&items, db_col_text(st, 7));
        sb_appendf(&items, ",\"created_at\":%lld,\"handled_at\":", db_col_int(st, 8));
        if (db_col_is_null(st, 9))
            sb_append(&items, "null");
        else
            sb_appendf(&items, "%lld", db_col_int(st, 9));
        sb_append(&items, ",\"question_stem\":");
        sb_json_str(&items, db_col_text(st, 10) ? db_col_text(st, 10) : "");
        sb_append(&items, "}");
    }
    db_finalize(st);
    long long pending = 0;
    count_pending_appeals(r->db, &pending);
    free(status);
    Sb b;
    sb_init(&b);
    sb_appendf(&b, "{\"pending_count\":%lld,\"items\":[", pending);
    if (items.p)
        sb_append(&b, items.p);
    sb_append(&b, "]}");
    sb_free(&items);
    res_ok_json(res, b.p);
    sb_free(&b);
}

static void h_admin_appeal_resolve(HttpReq *r, HttpRes *res)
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
    int accept = jbool(j, "accept", 0);
    const char *resolution = jstr(j, "resolution", "");
    if (strlen(resolution) > 2000) {
        json_free(j);
        res_error(res, 422, "invalid_resolution", "处理说明过长");
        return;
    }
    Prep *st = db_prep(r->db,
                       "SELECT user_id,question_id,attempt_id,status FROM appeals WHERE id=?");
    db_bind_int(st, 1, id);
    if (!st || db_step(st) != SQLITE_ROW) {
        db_finalize(st);
        json_free(j);
        res_error(res, 404, "not_found", "申诉不存在");
        return;
    }
    long long user_id = db_col_int(st, 0);
    long long qid = db_col_int(st, 1);
    long long attempt_id = db_col_int(st, 2);
    char *status = xstrdup(db_col_text(st, 3) ? db_col_text(st, 3) : "");
    db_finalize(st);
    if (strcmp(status, "pending") != 0) {
        free(status);
        json_free(j);
        res_error(res, 409, "already_handled", "该申诉已处理");
        return;
    }
    free(status);
    if (db_begin(r->db) != 0) {
        json_free(j);
        res_error(res, 500, "server_error", "处理失败");
        return;
    }
    Prep *up = db_prep(r->db,
                       "UPDATE appeals SET status=?, resolution=?, handled_by=?, handled_at=?"
                       " WHERE id=? AND status='pending'");
    db_bind_text(up, 1, accept ? "accepted" : "rejected");
    db_bind_text(up, 2, resolution);
    db_bind_int(up, 3, r->user->id);
    db_bind_int(up, 4, now_s());
    db_bind_int(up, 5, id);
    db_done(up);
    db_finalize(up);
    if (accept) {
        Prep *a = db_prep(r->db, "UPDATE attempts SET is_correct=1 WHERE id=?");
        db_bind_int(a, 1, attempt_id);
        db_done(a);
        db_finalize(a);
        apply_wrong_state(r->db, user_id, qid, 1);
    }
    audit_log(r, accept ? "appeal_accept" : "appeal_reject", "appeal", id, "{}");
    db_commit(r->db);
    json_free(j);
    Sb b;
    sb_init(&b);
    sb_appendf(&b, "{\"status\":\"%s\"}", accept ? "accepted" : "rejected");
    res_ok_json(res, b.p);
    sb_free(&b);
}

void appeals_register_routes(Router *rt)
{
    router_add(rt, "POST", "/api/appeals", h_appeal_create);
    router_add(rt, "GET", "/api/appeals", h_appeals_list);
    router_add(rt, "GET", "/api/admin/appeals", h_admin_appeals);
    router_add(rt, "POST", "/api/admin/appeals/:id/resolve", h_admin_appeal_resolve);
}
