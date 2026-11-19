#include "qb.h"

#include <pthread.h>
#include <unistd.h>

static pthread_t g_sweeper;
static volatile int g_stop;

static long long exam_id_param(HttpReq *r)
{
    long long id = 0;
    str_to_ll(r->params[0], &id);
    return id;
}

static int exam_owned(Db *db, long long id, long long user_id)
{
    Prep *st = db_prep(db, "SELECT user_id FROM exams WHERE id=?");
    db_bind_int(st, 1, id);
    int ok = 0;
    if (st && db_step(st) == SQLITE_ROW)
        ok = db_col_int(st, 0) == user_id;
    db_finalize(st);
    return ok;
}

/* Grade one exam item.  Returns 1 correct, 0 wrong, -1 ungraded (short answer AI
 * failure).  *graded_by receives "rule" or "ai". */
static int grade_exam_item(Db *db, long long user_id, Json *snapshot, Json *answer,
                           char **graded_by, char **reason)
{
    *graded_by = xstrdup("rule");
    QType t = qtype_parse(jstr(snapshot, "type", ""));
    if (!answer || answer_is_empty(answer)) {
        if (t == QT_SHORT) {
            return 0;
        }
        return 0;
    }
    if (t == QT_SHORT) {
        AiCred cred;
        memset(&cred, 0, sizeof(cred));
        if (!ai_effective_config(db, user_id, &cred)) {
            free(*graded_by);
            *graded_by = xstrdup("pending");
            return -1;
        }
        ai_cred_free(&cred);
        char *ref = NULL;
        char *err = NULL;
        int rc = ai_grade_short(db, user_id, snapshot, answer, reason, &ref, &err);
        free(ref);
        free(err);
        if (rc < 0) {
            free(*graded_by);
            *graded_by = xstrdup("pending");
            return -1;
        }
        free(*graded_by);
        *graded_by = xstrdup("ai");
        return rc;
    }
    int rc = grade_rule(t, snapshot, answer);
    return rc == 1 ? 1 : 0;
}

/* Submit an exam; idempotent.  Returns 0 submitted now, 1 already submitted,
 * -1 error. */
static int exam_submit(Db *db, long long exam_id, int auto_submit, char **err)
{
    *err = NULL;
    Prep *st = db_prep(db,
                       "SELECT user_id,bank_id,status,ends_at,question_count FROM exams WHERE id=?");
    db_bind_int(st, 1, exam_id);
    if (!st || db_step(st) != SQLITE_ROW) {
        db_finalize(st);
        *err = xstrdup("考试不存在");
        return -1;
    }
    long long user_id = db_col_int(st, 0);
    long long bank_id = db_col_int(st, 1);
    char *status = xstrdup(db_col_text(st, 2) ? db_col_text(st, 2) : "");
    db_finalize(st);
    if (strcmp(status, "submitted") == 0) {
        free(status);
        return 1;
    }
    free(status);

    if (db_begin(db) != 0) {
        *err = xstrdup("交卷失败");
        return -1;
    }
    /* re-check inside the write transaction: the sweeper or another request
     * may have submitted the exam while we were waiting for the write lock. */
    Prep *chk = db_prep(db, "SELECT status FROM exams WHERE id=?");
    db_bind_int(chk, 1, exam_id);
    int already = 0;
    if (chk && db_step(chk) == SQLITE_ROW) {
        const char *st = db_col_text(chk, 0);
        already = st && strcmp(st, "submitted") == 0;
    }
    db_finalize(chk);
    if (already) {
        db_rollback(db);
        return 1;
    }
    int correct_count = 0, total = 0;
    Prep *items = db_prep(db,
                          "SELECT id,snapshot,answer FROM exam_items WHERE exam_id=? ORDER BY position");
    db_bind_int(items, 1, exam_id);
    while (items && db_step(items) == SQLITE_ROW) {
        long long item_id = db_col_int(items, 0);
        const char *snap_s = db_col_text(items, 1);
        const char *ans_s = db_col_text(items, 2);
        Json *snap = snap_s ? json_parse(snap_s, strlen(snap_s), NULL) : NULL;
        Json *ans = ans_s ? json_parse(ans_s, strlen(ans_s), NULL) : NULL;
        total++;
        int is_correct = 0;
        char *graded_by = xstrdup("rule");
        char *reason = NULL;
        if (snap) {
            is_correct = grade_exam_item(db, user_id, snap, ans, &graded_by, &reason);
        }
        free(reason);
        if (is_correct > 0)
            correct_count++;
        Prep *up = db_prep(db,
                           "UPDATE exam_items SET is_correct=?, graded_by=? WHERE id=?");
        if (is_correct < 0)
            db_bind_null(up, 1);
        else
            db_bind_int(up, 1, is_correct);
        db_bind_text(up, 2, graded_by);
        db_bind_int(up, 3, item_id);
        db_done(up);
        db_finalize(up);
        if (snap && is_correct >= 0) {
            long long qid = jint(snap, "question_id", 0);
            if (qid) {
                int exists = 0;
                Prep *chk = db_prep(db, "SELECT 1 FROM questions WHERE id=?");
                db_bind_int(chk, 1, qid);
                if (chk && db_step(chk) == SQLITE_ROW)
                    exists = 1;
                db_finalize(chk);
                if (exists) {
                    char *ans_json = ans ? json_dump(ans) : xstrdup("{}");
                    long long aid = 0;
                    if (record_attempt(db, user_id, qid, bank_id, exam_id, 0, ans_json,
                                       is_correct, graded_by, NULL, &aid) == 0) {
                        apply_wrong_state(db, user_id, qid, is_correct);
                    }
                    free(ans_json);
                }
            }
        }
        free(graded_by);
        json_free(snap);
        json_free(ans);
    }
    db_finalize(items);

    Prep *up = db_prep(db,
                       "UPDATE exams SET status='submitted', submitted_at=?, auto_submitted=?,"
                       " correct_count=?, total=? WHERE id=? AND status='in_progress'");
    db_bind_int(up, 1, now_s());
    db_bind_int(up, 2, auto_submit ? 1 : 0);
    db_bind_int(up, 3, correct_count);
    db_bind_int(up, 4, total);
    db_bind_int(up, 5, exam_id);
    db_done(up);
    db_finalize(up);
    if (db_commit(db) != 0) {
        *err = xstrdup("交卷失败");
        return -1;
    }
    return 0;
}

/* ------------------------------------------------------------------ */
/* JSON builders                                                       */
/* ------------------------------------------------------------------ */
static void append_exam_meta(Sb *b, Prep *st)
{
    sb_appendf(b, "{\"id\":%lld,\"bank_id\":%lld,\"question_count\":%lld,"
                  "\"duration_sec\":%lld,\"started_at\":%lld,\"ends_at\":%lld,\"status\":",
               db_col_int(st, 0), db_col_int(st, 1), db_col_int(st, 2), db_col_int(st, 3),
               db_col_int(st, 4), db_col_int(st, 5));
    sb_json_str(b, db_col_text(st, 6));
    sb_appendf(b, ",\"correct_count\":%lld,\"total\":%lld,\"submitted_at\":", db_col_int(st, 7),
               db_col_int(st, 8));
    if (db_col_is_null(st, 9))
        sb_append(b, "null");
    else
        sb_appendf(b, "%lld", db_col_int(st, 9));
    sb_append(b, ",\"bank_name\":");
    sb_json_str(b, db_col_text(st, 10));
    sb_append(b, ",\"auto_submitted\":");
    sb_append(b, db_col_int(st, 11) ? "true" : "false");
    sb_append(b, "}");
}

static const char *EXAM_SELECT =
    "SELECT e.id,e.bank_id,e.question_count,e.duration_sec,e.started_at,e.ends_at,e.status,"
    " e.correct_count,e.total,e.submitted_at,b.name,e.auto_submitted"
    " FROM exams e JOIN banks b ON b.id=e.bank_id";

static void send_exam(HttpReq *r, HttpRes *res, long long exam_id, int include_answers)
{
    char *sql = xasprintf("%s WHERE e.id=?", EXAM_SELECT);
    Prep *st = db_prep(r->db, sql);
    free(sql);
    db_bind_int(st, 1, exam_id);
    if (!st || db_step(st) != SQLITE_ROW) {
        db_finalize(st);
        res_error(res, 404, "not_found", "考试不存在");
        return;
    }
    Sb b;
    sb_init(&b);
    append_exam_meta(&b, st);
    db_finalize(st);
    /* remove trailing '}' and append items */
    if (b.len && b.p[b.len - 1] == '}')
        b.p[--b.len] = '\0';

    Prep *it = db_prep(r->db,
                       "SELECT id,snapshot,answer,is_correct,graded_by FROM exam_items"
                       " WHERE exam_id=? ORDER BY position");
    db_bind_int(it, 1, exam_id);
    sb_append(&b, ",\"items\":[");
    int first = 1;
    while (it && db_step(it) == SQLITE_ROW) {
        if (!first)
            sb_putc(&b, ',');
        first = 0;
        long long item_id = db_col_int(it, 0);
        const char *snap_s = db_col_text(it, 1);
        const char *ans_s = db_col_text(it, 2);
        Json *snap = snap_s ? json_parse(snap_s, strlen(snap_s), NULL) : NULL;
        if (!snap)
            continue;
        sb_appendf(&b, "{\"id\":%lld,\"type\":", item_id);
        sb_json_str(&b, jstr(snap, "type", "single"));
        sb_append(&b, ",\"stem\":");
        sb_json_str(&b, jstr(snap, "stem", ""));
        sb_append(&b, ",\"options\":");
        char *opt = json_dump(jobj_get(snap, "options"));
        sb_append(&b, opt && *opt ? opt : "[]");
        free(opt);
        sb_append(&b, ",\"knowledge_points\":");
        char *kp = json_dump(jobj_get(snap, "knowledge_points"));
        sb_append(&b, kp && *kp ? kp : "[]");
        free(kp);
        sb_append(&b, ",\"source_type\":");
        sb_json_str(&b, jstr(snap, "source_type", "manual"));
        sb_appendf(&b, ",\"origin_question_id\":%lld", jint(snap, "origin_question_id", 0));
        sb_appendf(&b, ",\"blank_count\":%zu", jlen(jarr(jobj_get(snap, "answer"), "blanks")));
        sb_append(&b, ",\"origin_stem\":");
        if (jstr(snap, "origin_stem", NULL))
            sb_json_str(&b, jstr(snap, "origin_stem", ""));
        else
            sb_append(&b, "null");
        sb_append(&b, ",\"answer\":");
        if (ans_s)
            sb_append(&b, ans_s);
        else
            sb_append(&b, "null");
        if (include_answers) {
            sb_append(&b, ",\"correct_answer\":");
            char *ca = json_dump(jobj_get(snap, "answer"));
            sb_append(&b, ca && *ca ? ca : "{}");
            free(ca);
            sb_append(&b, ",\"explanation\":");
            sb_json_str(&b, jstr(snap, "explanation", ""));
            sb_append(&b, ",\"graded_by\":");
            sb_json_str(&b, db_col_text(it, 4) ? db_col_text(it, 4) : "rule");
            sb_append(&b, ",\"is_correct\":");
            if (db_col_is_null(it, 3))
                sb_append(&b, "null");
            else
                sb_append(&b, db_col_int(it, 3) ? "true" : "false");
        }
        sb_append(&b, "}");
        json_free(snap);
    }
    db_finalize(it);
    sb_append(&b, "]}");
    res_ok_json(res, b.p);
    sb_free(&b);
}

/* ------------------------------------------------------------------ */
/* handlers                                                            */
/* ------------------------------------------------------------------ */
static void h_exam_create(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    if (!rate_allow("exam_create", r->ip, 30, 60)) {
        res_error(res, 429, "rate_limited", "操作过于频繁，请稍后再试");
        return;
    }
    Json *j = req_json(r);
    if (!j) {
        res_error(res, 400, "bad_request", "请求格式错误");
        return;
    }
    long long bank_id = jint(j, "bank_id", 0);
    long long count = jint(j, "question_count", 0);
    long long duration_min = jint(j, "duration_minutes", 0);
    if (!bank_id || !bank_is_owned(r->db, bank_id, r->user->id, 0)) {
        json_free(j);
        res_error(res, 404, "not_found", "题库不存在");
        return;
    }
    if (count < 1 || count > 200) {
        json_free(j);
        res_error(res, 422, "invalid_count", "题量需为 1-200");
        return;
    }
    if (duration_min < 1 || duration_min > 300) {
        json_free(j);
        res_error(res, 422, "invalid_duration", "考试时长需为 1-300 分钟");
        return;
    }
    Prep *c = db_prep(r->db, "SELECT COUNT(*) FROM questions WHERE bank_id=?");
    db_bind_int(c, 1, bank_id);
    long long available = 0;
    if (c && db_step(c) == SQLITE_ROW)
        available = db_col_int(c, 0);
    db_finalize(c);
    if (available == 0) {
        json_free(j);
        res_error(res, 422, "empty_bank", "题库中还没有题目");
        return;
    }
    long long actual = count > available ? available : count;
    int adjusted = actual != count;

    /* snapshot rows */
    Sb ids;
    sb_init(&ids);
    Prep *sel = db_prep(r->db,
                        "SELECT id,type,stem,options,answer,explanation,knowledge_points,"
                        " grading_criteria,case_sensitive,source_type,"
                        " COALESCE(origin_question_id,0) FROM questions WHERE bank_id=?"
                        " ORDER BY RANDOM() LIMIT ?");
    db_bind_int(sel, 1, bank_id);
    db_bind_int(sel, 2, actual);
    long long now = now_s();
    if (db_begin(r->db) != 0) {
        db_finalize(sel);
        json_free(j);
        sb_free(&ids);
        res_error(res, 500, "server_error", "创建考试失败");
        return;
    }
    Prep *ins = db_prep(r->db,
                        "INSERT INTO exams(user_id,bank_id,question_count,duration_sec,started_at,"
                        " ends_at,status,correct_count,total,created_at)"
                        " VALUES(?,?,?,?,?,?,'in_progress',0,?,?)");
    db_bind_int(ins, 1, r->user->id);
    db_bind_int(ins, 2, bank_id);
    db_bind_int(ins, 3, actual);
    db_bind_int(ins, 4, duration_min * 60);
    db_bind_int(ins, 5, now);
    db_bind_int(ins, 6, now + duration_min * 60);
    db_bind_int(ins, 7, actual);
    db_bind_int(ins, 8, now);
    int ok = db_done(ins);
    db_finalize(ins);
    if (!ok) {
        db_rollback(r->db);
        db_finalize(sel);
        json_free(j);
        sb_free(&ids);
        res_error(res, 409, "active_exam", "已有未完成的模拟考试，请先完成或等待结束");
        return;
    }
    long long exam_id = db_lastid(r->db);
    int position = 0;
    while (db_step(sel) == SQLITE_ROW) {
        Json *snap = json_obj_new();
        json_obj_set_str(snap, "type", db_col_text(sel, 1) ? db_col_text(sel, 1) : "single");
        json_obj_set_str(snap, "stem", db_col_text(sel, 2) ? db_col_text(sel, 2) : "");
        const char *opts = db_col_text(sel, 3);
        Json *optj = opts && *opts ? json_parse(opts, strlen(opts), NULL) : NULL;
        json_obj_set(snap, "options", optj ? optj : json_arr_new());
        const char *ans = db_col_text(sel, 4);
        Json *ansj = ans && *ans ? json_parse(ans, strlen(ans), NULL) : NULL;
        json_obj_set(snap, "answer", ansj ? ansj : json_obj_new());
        json_obj_set_str(snap, "explanation", db_col_text(sel, 5) ? db_col_text(sel, 5) : "");
        const char *kp = db_col_text(sel, 6);
        Json *kpj = kp && *kp ? json_parse(kp, strlen(kp), NULL) : NULL;
        json_obj_set(snap, "knowledge_points", kpj ? kpj : json_arr_new());
        json_obj_set_str(snap, "grading_criteria", db_col_text(sel, 7) ? db_col_text(sel, 7) : "");
        json_obj_set_bool(snap, "case_sensitive", (int)db_col_int(sel, 8));
        json_obj_set_str(snap, "source_type", db_col_text(sel, 9) ? db_col_text(sel, 9) : "manual");
        json_obj_set_int(snap, "origin_question_id", db_col_int(sel, 10));
        json_obj_set_int(snap, "question_id", db_col_int(sel, 0));
        const char *origin_stem = NULL;
        if (db_col_int(sel, 10)) {
            Prep *os = db_prep(r->db, "SELECT stem FROM questions WHERE id=?");
            db_bind_int(os, 1, db_col_int(sel, 10));
            if (os && db_step(os) == SQLITE_ROW)
                origin_stem = db_col_text(os, 0);
            if (origin_stem)
                json_obj_set_str(snap, "origin_stem", origin_stem);
            db_finalize(os);
        }
        char *snap_s = json_dump(snap);
        json_free(snap);
        Prep *item = db_prep(r->db,
                             "INSERT INTO exam_items(exam_id,question_id,position,snapshot)"
                             " VALUES(?,?,?,?)");
        db_bind_int(item, 1, exam_id);
        db_bind_int(item, 2, db_col_int(sel, 0));
        db_bind_int(item, 3, position++);
        db_bind_text(item, 4, snap_s);
        db_done(item);
        db_finalize(item);
        free(snap_s);
    }
    db_finalize(sel);
    Prep *upd = db_prep(r->db, "UPDATE exams SET total=? WHERE id=?");
    db_bind_int(upd, 1, position);
    db_bind_int(upd, 2, exam_id);
    db_done(upd);
    db_finalize(upd);
    audit_log(r, "exam_create", "exam", exam_id, "{}");
    db_commit(r->db);
    json_free(j);
    sb_free(&ids);
    Sb b;
    sb_init(&b);
    sb_appendf(&b, "{\"id\":%lld,\"question_count\":%d,\"requested\":%lld,\"adjusted\":%s,"
                   "\"duration_sec\":%lld,\"ends_at\":%lld}",
               exam_id, position, count, adjusted ? "true" : "false", duration_min * 60,
               now + duration_min * 60);
    res_ok_json(res, b.p);
    sb_free(&b);
}

static void h_exam_get(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    long long id = exam_id_param(r);
    if (!exam_owned(r->db, id, r->user->id)) {
        res_error(res, 404, "not_found", "考试不存在");
        return;
    }
    Prep *st = db_prep(r->db, "SELECT status,ends_at FROM exams WHERE id=?");
    db_bind_int(st, 1, id);
    char *status = NULL;
    long long ends = 0;
    if (st && db_step(st) == SQLITE_ROW) {
        status = xstrdup(db_col_text(st, 0) ? db_col_text(st, 0) : "");
        ends = db_col_int(st, 1);
    }
    db_finalize(st);
    if (status && strcmp(status, "in_progress") == 0 && now_s() > ends) {
        char *err = NULL;
        exam_submit(r->db, id, 1, &err);
        free(err);
        free(status);
        send_exam(r, res, id, 1);
        return;
    }
    send_exam(r, res, id, status && strcmp(status, "submitted") == 0);
    free(status);
}

static void h_exam_save_answers(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    long long id = exam_id_param(r);
    if (!exam_owned(r->db, id, r->user->id)) {
        res_error(res, 404, "not_found", "考试不存在");
        return;
    }
    Prep *st = db_prep(r->db, "SELECT status,ends_at FROM exams WHERE id=?");
    db_bind_int(st, 1, id);
    char *status = NULL;
    long long ends = 0;
    if (st && db_step(st) == SQLITE_ROW) {
        status = xstrdup(db_col_text(st, 0) ? db_col_text(st, 0) : "");
        ends = db_col_int(st, 1);
    }
    db_finalize(st);
    if (!status || strcmp(status, "in_progress") != 0) {
        free(status);
        res_error(res, 409, "exam_submitted", "考试已结束");
        return;
    }
    free(status);
    if (now_s() > ends) {
        char *err = NULL;
        exam_submit(r->db, id, 1, &err);
        free(err);
        res_error(res, 409, "exam_expired", "考试时间已到，已自动交卷");
        return;
    }
    Json *j = req_json(r);
    Json *answers = j ? jarr(j, "answers") : NULL;
    if (!answers) {
        json_free(j);
        res_error(res, 400, "bad_request", "参数不完整");
        return;
    }
    if (db_begin(r->db) != 0) {
        json_free(j);
        res_error(res, 500, "server_error", "保存失败");
        return;
    }
    int saved = 0;
    for (size_t i = 0; i < jlen(answers); i++) {
        Json *a = jidx(answers, i);
        long long item_id = a ? jint(a, "item_id", 0) : 0;
        Json *ans = a ? jobj_get(a, "answer") : NULL;
        if (!item_id || !ans)
            continue;
        Prep *chk = db_prep(r->db, "SELECT 1 FROM exam_items WHERE id=? AND exam_id=?");
        db_bind_int(chk, 1, item_id);
        db_bind_int(chk, 2, id);
        int ok = chk && db_step(chk) == SQLITE_ROW;
        db_finalize(chk);
        if (!ok)
            continue;
        char *ans_s = json_dump(ans);
        Prep *up = db_prep(r->db, "UPDATE exam_items SET answer=?, answered_at=? WHERE id=?");
        db_bind_text(up, 1, ans_s);
        db_bind_int(up, 2, now_s());
        db_bind_int(up, 3, item_id);
        db_done(up);
        db_finalize(up);
        free(ans_s);
        saved++;
    }
    db_commit(r->db);
    json_free(j);
    Sb b;
    sb_init(&b);
    sb_appendf(&b, "{\"saved\":%d}", saved);
    res_ok_json(res, b.p);
    sb_free(&b);
}

static void h_exam_submit(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    long long id = exam_id_param(r);
    if (!exam_owned(r->db, id, r->user->id)) {
        res_error(res, 404, "not_found", "考试不存在");
        return;
    }
    Json *j = req_json(r);
    if (!j || !jbool(j, "confirm", 0)) {
        json_free(j);
        res_error(res, 400, "confirm_required", "提前交卷需要确认操作");
        return;
    }
    json_free(j);
    char *err = NULL;
    int rc = exam_submit(r->db, id, 0, &err);
    if (rc < 0) {
        res_error(res, 500, "server_error", err ? err : "交卷失败");
        free(err);
        return;
    }
    send_exam(r, res, id, 1);
}

static void h_exam_list(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    Prep *st = db_prep(r->db,
                       "SELECT e.id,e.bank_id,e.question_count,e.duration_sec,e.started_at,e.ends_at,"
                       " e.status,e.correct_count,e.total,e.submitted_at,b.name,e.auto_submitted"
                       " FROM exams e JOIN banks b ON b.id=e.bank_id WHERE e.user_id=?"
                       " ORDER BY e.id DESC LIMIT 50");
    db_bind_int(st, 1, r->user->id);
    Sb b;
    sb_init(&b);
    sb_append(&b, "{\"items\":[");
    int first = 1;
    while (st && db_step(st) == SQLITE_ROW) {
        if (!first)
            sb_putc(&b, ',');
        first = 0;
        append_exam_meta(&b, st);
    }
    db_finalize(st);
    sb_append(&b, "]}");
    res_ok_json(res, b.p);
    sb_free(&b);
}

static void h_exam_regrade(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    long long id = exam_id_param(r);
    long long item_id = 0;
    if (r->nparams > 1)
        str_to_ll(r->params[1], &item_id);
    if (!exam_owned(r->db, id, r->user->id)) {
        res_error(res, 404, "not_found", "考试不存在");
        return;
    }
    Prep *st = db_prep(r->db,
                       "SELECT snapshot,answer FROM exam_items WHERE id=? AND exam_id=?");
    db_bind_int(st, 1, item_id);
    db_bind_int(st, 2, id);
    if (!st || db_step(st) != SQLITE_ROW) {
        db_finalize(st);
        res_error(res, 404, "not_found", "题目不存在");
        return;
    }
    const char *snap_s = db_col_text(st, 0);
    const char *ans_s = db_col_text(st, 1);
    Json *snap = snap_s ? json_parse(snap_s, strlen(snap_s), NULL) : NULL;
    Json *ans = ans_s ? json_parse(ans_s, strlen(ans_s), NULL) : NULL;
    db_finalize(st);
    if (!snap || qtype_parse(jstr(snap, "type", "")) != QT_SHORT) {
        json_free(snap);
        json_free(ans);
        res_error(res, 422, "not_regradable", "只有简答题可以重新评分");
        return;
    }
    char *graded_by = NULL;
    char *reason = NULL;
    int rc = grade_exam_item(r->db, r->user->id, snap, ans, &graded_by, &reason);
    free(reason);
    if (rc < 0) {
        free(graded_by);
        json_free(snap);
        json_free(ans);
        res_error(res, 502, "ai_failed", "AI 评分失败，请稍后重试");
        return;
    }
    Prep *up = db_prep(r->db, "UPDATE exam_items SET is_correct=?, graded_by=? WHERE id=?");
    db_bind_int(up, 1, rc);
    db_bind_text(up, 2, graded_by);
    db_bind_int(up, 3, item_id);
    db_done(up);
    db_finalize(up);
    free(graded_by);
    db_execf(r->db,
             "UPDATE exams SET correct_count=(SELECT COUNT(*) FROM exam_items WHERE exam_id=%lld"
             " AND is_correct=1) WHERE id=%lld",
             id, id);
    json_free(snap);
    json_free(ans);
    send_exam(r, res, id, 1);
}

/* ------------------------------------------------------------------ */
/* sweeper                                                             */
/* ------------------------------------------------------------------ */
static void *sweeper_main(void *arg)
{
    (void)arg;
    while (!g_stop) {
        for (int i = 0; i < 15 && !g_stop; i++)
            usleep(1000 * 1000);
        if (g_stop)
            break;
        Db *db = db_acquire();
        long long ids[64];
        int n = 0;
        Prep *st = db_prep(db,
                           "SELECT id FROM exams WHERE status='in_progress' AND ends_at<? LIMIT 64");
        db_bind_int(st, 1, now_s());
        while (st && db_step(st) == SQLITE_ROW && n < 64)
            ids[n++] = db_col_int(st, 0);
        db_finalize(st);
        for (int i = 0; i < n; i++) {
            char *err = NULL;
            if (exam_submit(db, ids[i], 1, &err) == 0)
                log_info("exam %lld auto submitted", ids[i]);
            free(err);
        }
        db_release(db);
    }
    return NULL;
}

void exams_start_sweeper(void)
{
    if (pthread_create(&g_sweeper, NULL, sweeper_main, NULL) != 0)
        log_warn("cannot start exam sweeper");
}

void exams_stop_sweeper(void)
{
    g_stop = 1;
    pthread_join(g_sweeper, NULL);
}

void exams_register_routes(Router *rt)
{
    router_add(rt, "POST", "/api/exams", h_exam_create);
    router_add(rt, "GET", "/api/exams", h_exam_list);
    router_add(rt, "GET", "/api/exams/:id", h_exam_get);
    router_add(rt, "PATCH", "/api/exams/:id/answers", h_exam_save_answers);
    router_add(rt, "POST", "/api/exams/:id/submit", h_exam_submit);
    router_add(rt, "POST", "/api/exams/:id/items/:item/regrade", h_exam_regrade);
}
