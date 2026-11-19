#include "qb.h"

#include <ctype.h>

/* ------------------------------------------------------------------ */
/* shared attempt / wrong-state bookkeeping                            */
/* ------------------------------------------------------------------ */
int record_attempt(Db *db, long long user_id, long long qid, long long bank_id,
                   long long exam_id, long long session_id, const char *answer_json,
                   int is_correct, const char *graded_by, const char *client_submission_id,
                   long long *attempt_id_out)
{
    if (attempt_id_out)
        *attempt_id_out = 0;
    if (client_submission_id && *client_submission_id) {
        Prep *q = db_prep(db, "SELECT id FROM attempts WHERE user_id=? AND client_submission_id=?");
        db_bind_int(q, 1, user_id);
        db_bind_text(q, 2, client_submission_id);
        int dup = q && db_step(q) == SQLITE_ROW;
        if (dup && attempt_id_out)
            *attempt_id_out = db_col_int(q, 0);
        db_finalize(q);
        if (dup)
            return 1;
    }
    Prep *st = db_prep(db,
                       "INSERT INTO attempts(user_id,question_id,bank_id,exam_id,practice_session_id,"
                       " answer,is_correct,graded_by,client_submission_id,created_at)"
                       " VALUES(?,?,?,?,?,?,?,?,?,?)");
    db_bind_int(st, 1, user_id);
    db_bind_int(st, 2, qid);
    db_bind_int(st, 3, bank_id);
    if (exam_id)
        db_bind_int(st, 4, exam_id);
    else
        db_bind_null(st, 4);
    if (session_id)
        db_bind_int(st, 5, session_id);
    else
        db_bind_null(st, 5);
    db_bind_text(st, 6, answer_json ? answer_json : "{}");
    db_bind_int(st, 7, is_correct ? 1 : 0);
    db_bind_text(st, 8, graded_by ? graded_by : "rule");
    db_bind_text(st, 9, client_submission_id);
    db_bind_int(st, 10, now_s());
    int ok = db_done(st);
    db_finalize(st);
    if (!ok) {
        if (client_submission_id && *client_submission_id) {
            /* concurrent duplicate submission won the race: replay it */
            Prep *q2 = db_prep(db,
                               "SELECT id FROM attempts WHERE user_id=? AND client_submission_id=?");
            db_bind_int(q2, 1, user_id);
            db_bind_text(q2, 2, client_submission_id);
            if (q2 && db_step(q2) == SQLITE_ROW) {
                if (attempt_id_out)
                    *attempt_id_out = db_col_int(q2, 0);
                db_finalize(q2);
                return 1;
            }
            db_finalize(q2);
        }
        return -1;
    }
    if (attempt_id_out)
        *attempt_id_out = db_lastid(db);
    return 0;
}

static long long user_threshold(Db *db, long long user_id)
{
    long long n = 3;
    Prep *st = db_prep(db, "SELECT wrong_threshold FROM user_settings WHERE user_id=?");
    db_bind_int(st, 1, user_id);
    if (st && db_step(st) == SQLITE_ROW)
        n = db_col_int(st, 0);
    db_finalize(st);
    if (n < 1)
        n = 3;
    return n;
}

static void ensure_settings(Db *db, long long user_id)
{
    Prep *st = db_prep(db, "INSERT OR IGNORE INTO user_settings(user_id,updated_at) VALUES(?,?)");
    db_bind_int(st, 1, user_id);
    db_bind_int(st, 2, now_s());
    db_done(st);
    db_finalize(st);
}

/* Upsert wrong entry for a normal (non-derived) question. */
static void normal_wrong_upsert(Db *db, long long user_id, long long qid, int increment,
                                int reset_streak, int active)
{
    Prep *st = db_prep(db,
                       "INSERT INTO wrong_entries(user_id,question_id,kind,wrong_count,last_wrong_at,"
                       " streak_correct,mastered,active,created_at,updated_at)"
                       " VALUES(?,?,'normal',?,?,0,0,?,?,?)"
                       " ON CONFLICT(user_id,question_id) DO UPDATE SET"
                       " wrong_count=wrong_count+excluded.wrong_count,"
                       " last_wrong_at=excluded.last_wrong_at,"
                       " streak_correct=CASE WHEN ? THEN 0 ELSE streak_correct END,"
                       " active=excluded.active, mastered=0, updated_at=excluded.updated_at");
    db_bind_int(st, 1, user_id);
    db_bind_int(st, 2, qid);
    db_bind_int(st, 3, increment);
    db_bind_int(st, 4, now_s());
    db_bind_int(st, 5, active);
    db_bind_int(st, 6, now_s());
    db_bind_int(st, 7, now_s());
    db_bind_int(st, 8, reset_streak);
    db_done(st);
    db_finalize(st);
}

void apply_wrong_state(Db *db, long long user_id, long long qid, int is_correct)
{
    long long n = user_threshold(db, user_id);
    ensure_settings(db, user_id);

    Prep *q = db_prep(db, "SELECT source_type, COALESCE(origin_question_id,0) FROM questions WHERE id=?");
    db_bind_int(q, 1, qid);
    if (!q || db_step(q) != SQLITE_ROW) {
        db_finalize(q);
        return;
    }
    const char *source = db_col_text(q, 0);
    long long origin = db_col_int(q, 1);
    int derived = source && strcmp(source, "ai_derived") == 0 && origin > 0 &&
                  origin != qid;
    db_finalize(q);

    if (!derived) {
        if (!is_correct) {
            normal_wrong_upsert(db, user_id, qid, 1, 1, 1);
            return;
        }
        Prep *st = db_prep(db,
                           "SELECT id,streak_correct,active FROM wrong_entries WHERE user_id=? AND question_id=?");
        db_bind_int(st, 1, user_id);
        db_bind_int(st, 2, qid);
        if (st && db_step(st) == SQLITE_ROW) {
            long long eid = db_col_int(st, 0);
            long long streak = db_col_int(st, 1) + 1;
            int mastered = streak >= n;
            db_finalize(st);
            Prep *u = db_prep(db,
                              "UPDATE wrong_entries SET streak_correct=?, active=?, mastered=?, updated_at=?"
                              " WHERE id=?");
            db_bind_int(u, 1, streak);
            db_bind_int(u, 2, mastered ? 0 : 1);
            db_bind_int(u, 3, mastered ? 1 : 0);
            db_bind_int(u, 4, now_s());
            db_bind_int(u, 5, eid);
            db_done(u);
            db_finalize(u);
        } else {
            db_finalize(st);
        }
        return;
    }

    /* derived question: update derived entry + per-origin counters */
    if (!is_correct) {
        Prep *st = db_prep(db,
                           "INSERT INTO wrong_entries(user_id,question_id,kind,wrong_count,last_wrong_at,"
                           " streak_correct,mastered,active,created_at,updated_at)"
                           " VALUES(?,?,'derived',1,?,0,0,1,?,?)"
                           " ON CONFLICT(user_id,question_id) DO UPDATE SET"
                           " wrong_count=wrong_count+1, last_wrong_at=excluded.last_wrong_at,"
                           " active=1, updated_at=excluded.updated_at");
        db_bind_int(st, 1, user_id);
        db_bind_int(st, 2, qid);
        db_bind_int(st, 3, now_s());
        db_bind_int(st, 4, now_s());
        db_bind_int(st, 5, now_s());
        db_done(st);
        db_finalize(st);

        Prep *o = db_prep(db,
                          "INSERT INTO origin_derived_stats(user_id,origin_id,correct_total,wrong_total,"
                          " mastered,updated_at) VALUES(?,?,0,1,0,?)"
                          " ON CONFLICT(user_id,origin_id) DO UPDATE SET"
                          " wrong_total=wrong_total+1, updated_at=excluded.updated_at");
        db_bind_int(o, 1, user_id);
        db_bind_int(o, 2, origin);
        db_bind_int(o, 3, now_s());
        db_done(o);
        db_finalize(o);

        Prep *w = db_prep(db,
                          "SELECT wrong_total FROM origin_derived_stats WHERE user_id=? AND origin_id=?");
        db_bind_int(w, 1, user_id);
        db_bind_int(w, 2, origin);
        long long wrong_total = 0;
        if (w && db_step(w) == SQLITE_ROW)
            wrong_total = db_col_int(w, 0);
        db_finalize(w);
        if (wrong_total > 0 && wrong_total % 2 == 0) {
            /* every two derived mistakes fold into one mistake on the origin */
            normal_wrong_upsert(db, user_id, origin, 1, 1, 1);
            Prep *r = db_prep(db,
                              "UPDATE wrong_entries SET streak_correct=0 WHERE user_id=? AND question_id=?");
            db_bind_int(r, 1, user_id);
            db_bind_int(r, 2, origin);
            db_done(r);
            db_finalize(r);
        }
        return;
    }

    Prep *o = db_prep(db,
                      "INSERT INTO origin_derived_stats(user_id,origin_id,correct_total,wrong_total,"
                      " mastered,updated_at) VALUES(?,?,1,0,0,?)"
                      " ON CONFLICT(user_id,origin_id) DO UPDATE SET"
                      " correct_total=correct_total+1, updated_at=excluded.updated_at");
    db_bind_int(o, 1, user_id);
    db_bind_int(o, 2, origin);
    db_bind_int(o, 3, now_s());
    db_done(o);
    db_finalize(o);

    Prep *w = db_prep(db,
                      "SELECT correct_total FROM origin_derived_stats WHERE user_id=? AND origin_id=?");
    db_bind_int(w, 1, user_id);
    db_bind_int(w, 2, origin);
    long long correct_total = 0;
    if (w && db_step(w) == SQLITE_ROW)
        correct_total = db_col_int(w, 0);
    db_finalize(w);
    if (correct_total >= 2 * n) {
        Prep *m = db_prep(db,
                          "UPDATE origin_derived_stats SET mastered=1 WHERE user_id=? AND origin_id=?");
        db_bind_int(m, 1, user_id);
        db_bind_int(m, 2, origin);
        db_done(m);
        db_finalize(m);
    }
}

/* ------------------------------------------------------------------ */
/* practice session helpers                                            */
/* ------------------------------------------------------------------ */
static void question_public_json(Sb *b, Prep *st)
{
    long long id = db_col_int(st, 0);
    const char *type = db_col_text(st, 1);
    const char *stem = db_col_text(st, 2);
    const char *options = db_col_text(st, 3);
    const char *kp = db_col_text(st, 4);
    const char *source = db_col_text(st, 5);
    long long origin = db_col_int(st, 6);
    const char *origin_stem = db_col_text(st, 7);
    long long bank_id = db_col_int(st, 8);
    const char *answer_s = db_col_text(st, 9);
    long long blank_count = 0;
    if (answer_s && *answer_s) {
        Json *ans = json_parse(answer_s, strlen(answer_s), NULL);
        if (ans) {
            Json *blanks = jarr(ans, "blanks");
            if (blanks)
                blank_count = (long long)jlen(blanks);
            json_free(ans);
        }
    }

    sb_appendf(b, "{\"id\":%lld,\"bank_id\":%lld,\"type\":", id, bank_id);
    sb_json_str(b, type ? type : "single");
    sb_append(b, ",\"stem\":");
    sb_json_str(b, stem ? stem : "");
    sb_append(b, ",\"options\":");
    sb_append(b, options && *options ? options : "[]");
    sb_append(b, ",\"knowledge_points\":");
    sb_append(b, kp && *kp ? kp : "[]");
    sb_append(b, ",\"source_type\":");
    sb_json_str(b, source ? source : "manual");
    sb_appendf(b, ",\"origin_question_id\":%lld", origin);
    sb_appendf(b, ",\"blank_count\":%lld", blank_count);
    sb_append(b, ",\"origin_stem\":");
    if (origin_stem)
        sb_json_str(b, origin_stem);
    else
        sb_append(b, "null");
    sb_append(b, "}");
}

static int session_owned(Db *db, long long sid, long long user_id, long long *bank_id)
{
    Prep *st = db_prep(db, "SELECT user_id,bank_id FROM practice_sessions WHERE id=?");
    db_bind_int(st, 1, sid);
    int ok = 0;
    if (st && db_step(st) == SQLITE_ROW) {
        ok = db_col_int(st, 0) == user_id;
        if (bank_id) {
            *bank_id = db_col_int(st, 1);
        }
    }
    db_finalize(st);
    return ok;
}

/* ------------------------------------------------------------------ */
/* AI grading helpers                                                  */
/* ------------------------------------------------------------------ */
static int ai_json_bool(Json *j, const char *key, int *found)
{
    Json *v = jobj_get(j, key);
    *found = 0;
    if (!v)
        return 0;
    *found = 1;
    if (v->t == J_BOOL)
        return v->b;
    if (v->t == J_STR)
        return str_ieq(v->s, "true") || strcmp(v->s, "通过") == 0 || strcmp(v->s, "正确") == 0;
    return 0;
}

static int ai_grade_fill(Db *db, long long user_id, Json *question, Json *answer, char **reason_out, char **err_out)
{
    char *qjson = json_dump(question);
    char *ajson = json_dump(answer);
    Sb up;
    sb_init(&up);
    sb_append(&up, "题目：\n");
    sb_append(&up, qjson);
    sb_append(&up, "\n\n用户作答：\n");
    sb_append(&up, ajson);
    sb_append(&up, "\n\n请判断用户填空作答是否正确。只返回 JSON：{\"matched\": true/false, \"reason\": \"简短理由\"}");
    free(qjson);
    free(ajson);
    char *text = NULL;
    char *err = NULL;
    int rc = ai_chat(db, user_id, "grade_fill",
                     "你是严谨的阅卷助手。只输出 JSON，不要输出其他内容。", up.p, &text, &err);
    sb_free(&up);
    if (rc != 0) {
        if (err_out)
            *err_out = err ? err : xstrdup("AI 判分失败");
        free(text);
        return -1;
    }
    Json *j = ai_extract_json(text);
    free(text);
    if (!j) {
        if (err_out)
            *err_out = xstrdup("AI 返回内容格式无效");
        free(err);
        return -1;
    }
    int found = 0;
    int matched = ai_json_bool(j, "matched", &found);
    if (!found) {
        json_free(j);
        if (err_out)
            *err_out = xstrdup("AI 返回缺少 matched 字段");
        free(err);
        return -1;
    }
    if (reason_out)
        *reason_out = xstrdup(jstr(j, "reason", ""));
    json_free(j);
    free(err);
    return matched ? 1 : 0;
}

int ai_grade_short(Db *db, long long user_id, Json *question, Json *answer,
                   char **reason_out, char **reference_out, char **err_out)
{
    char *qjson = json_dump(question);
    char *ajson = json_dump(answer);
    Sb up;
    sb_init(&up);
    sb_append(&up, "简答题评分。\n题目与评分标准：\n");
    sb_append(&up, qjson);
    sb_append(&up, "\n\n学生作答：\n");
    sb_append(&up, ajson);
    sb_append(&up, "\n\n请给出参考答案对照，只返回 JSON："
                   "{\"pass\": true/false, \"reason\": \"评分理由\", \"reference_answer\": \"参考答案对照\"}");
    free(qjson);
    free(ajson);
    char *text = NULL;
    char *err = NULL;
    int rc = ai_chat(db, user_id, "grade_short",
                     "你是严谨的阅卷助手，按评分标准判断学生作答是否通过。只输出 JSON。",
                     up.p, &text, &err);
    sb_free(&up);
    if (rc != 0) {
        if (err_out)
            *err_out = err ? err : xstrdup("AI 评分失败");
        free(text);
        return -1;
    }
    Json *j = ai_extract_json(text);
    free(text);
    if (!j) {
        if (err_out)
            *err_out = xstrdup("AI 返回内容格式无效");
        free(err);
        return -1;
    }
    int found = 0;
    int passed = ai_json_bool(j, "pass", &found);
    if (!found) {
        json_free(j);
        if (err_out)
            *err_out = xstrdup("AI 返回缺少 pass 字段");
        free(err);
        return -1;
    }
    if (reason_out)
        *reason_out = xstrdup(jstr(j, "reason", ""));
    if (reference_out)
        *reference_out = xstrdup(jstr(j, "reference_answer", jstr(question, "reference", "")));
    json_free(j);
    free(err);
    return passed ? 1 : 0;
}

/* ------------------------------------------------------------------ */
/* handlers                                                            */
/* ------------------------------------------------------------------ */
static void h_session_create(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    Json *j = req_json(r);
    long long bank_id = j ? jint(j, "bank_id", 0) : 0;
    int admin = r->user && str_ieq(r->user->role, "admin");
    if (!j || !bank_id || !bank_is_owned(r->db, bank_id, r->user->id, admin)) {
        json_free(j);
        res_error(res, 404, "not_found", "题库不存在");
        return;
    }
    Prep *c = db_prep(r->db, "SELECT COUNT(*) FROM questions WHERE bank_id=?");
    db_bind_int(c, 1, bank_id);
    long long total = 0;
    if (c && db_step(c) == SQLITE_ROW)
        total = db_col_int(c, 0);
    db_finalize(c);
    if (total == 0) {
        json_free(j);
        res_error(res, 422, "empty_bank", "题库中还没有题目");
        return;
    }
    Prep *st = db_prep(r->db,
                       "INSERT INTO practice_sessions(user_id,bank_id,created_at,last_active)"
                       " VALUES(?,?,?,?)");
    db_bind_int(st, 1, r->user->id);
    db_bind_int(st, 2, bank_id);
    db_bind_int(st, 3, now_s());
    db_bind_int(st, 4, now_s());
    int ok = db_done(st);
    db_finalize(st);
    json_free(j);
    if (!ok) {
        res_error(res, 500, "server_error", "创建练习失败");
        return;
    }
    Sb b;
    sb_init(&b);
    sb_appendf(&b, "{\"id\":%lld,\"bank_id\":%lld,\"question_count\":%lld}",
               db_lastid(r->db), bank_id, total);
    res_ok_json(res, b.p);
    sb_free(&b);
}

static void h_session_questions(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    long long sid = 0;
    str_to_ll(r->params[0], &sid);
    long long bank_id = 0;
    if (!session_owned(r->db, sid, r->user->id, &bank_id)) {
        res_error(res, 404, "not_found", "练习会话不存在");
        return;
    }
    char *type = qget(r, "type");
    long long page = 1, size = 200;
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
    if (size < 1 || size > 500)
        size = 200;

    Sb sql;
    sb_init(&sql);
    sb_append(&sql,
              "SELECT q.id,q.type,q.stem,q.options,q.knowledge_points,q.source_type,"
              " COALESCE(q.origin_question_id,0),o.stem,q.bank_id,q.answer"
              " FROM questions q LEFT JOIN questions o ON o.id=q.origin_question_id"
              " WHERE q.bank_id=?");
    if (type && qtype_parse(type) != QT_INVALID)
        sb_appendf(&sql, " AND q.type='%s'", qtype_name(qtype_parse(type)));
    sb_appendf(&sql, " ORDER BY q.id ASC LIMIT %lld OFFSET %lld", size, (page - 1) * size);
    Prep *st = db_prep(r->db, sql.p);
    sb_free(&sql);
    db_bind_int(st, 1, bank_id);
    Sb b;
    sb_init(&b);
    sb_append(&b, "{\"session_id\":");
    sb_appendf(&b, "%lld,\"bank_id\":%lld,\"items\":[", sid, bank_id);
    int first = 1;
    while (st && db_step(st) == SQLITE_ROW) {
        if (!first)
            sb_putc(&b, ',');
        first = 0;
        question_public_json(&b, st);
    }
    db_finalize(st);
    sb_append(&b, "]}");
    res_ok_json(res, b.p);
    sb_free(&b);
    free(type);
}

static void send_grade_response(HttpRes *res, long long attempt_id, int correct, const char *graded_by,
                                const char *ai_reason, const char *ai_reference, const char *answer_json,
                                const char *explanation, Json *question)
{
    Sb b;
    sb_init(&b);
    sb_appendf(&b, "{\"attempt_id\":%lld,\"correct\":%s,\"graded_by\":",
               attempt_id, correct ? "true" : "false");
    sb_json_str(&b, graded_by);
    sb_append(&b, ",\"correct_answer\":");
    sb_append(&b, answer_json ? answer_json : "{}");
    sb_append(&b, ",\"explanation\":");
    sb_json_str(&b, explanation ? explanation : "");
    if (ai_reason) {
        sb_append(&b, ",\"ai_reason\":");
        sb_json_str(&b, ai_reason);
    }
    if (ai_reference) {
        sb_append(&b, ",\"ai_reference\":");
        sb_json_str(&b, ai_reference);
    }
    sb_append(&b, ",\"question_type\":");
    sb_json_str(&b, jstr(question, "type", ""));
    sb_append(&b, ",\"source_type\":");
    sb_json_str(&b, jstr(question, "source_type", "manual"));
    sb_append(&b, "}");
    res_ok_json(res, b.p);
    sb_free(&b);
}

static void h_practice_submit(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    char submit_bucket[64];
    snprintf(submit_bucket, sizeof(submit_bucket), "submit:%lld", r->user->id);
    if (!rate_allow(submit_bucket, r->ip, 300, 60)) {
        res_error(res, 429, "rate_limited", "提交过于频繁，请稍后再试");
        return;
    }
    Json *j = req_json(r);
    if (!j) {
        res_error(res, 400, "bad_request", "请求格式错误");
        return;
    }
    long long sid = jint(j, "session_id", 0);
    long long qid = jint(j, "question_id", 0);
    Json *answer = jobj_get(j, "answer");
    const char *client_id = jstr(j, "client_submission_id", NULL);
    if (!sid || !qid || !answer || answer->t != J_OBJ) {
        json_free(j);
        res_error(res, 400, "bad_request", "参数不完整");
        return;
    }
    long long bank_id = 0;
    if (!session_owned(r->db, sid, r->user->id, &bank_id)) {
        json_free(j);
        res_error(res, 404, "not_found", "练习会话不存在");
        return;
    }
    long long qbank = 0;
    Prep *q = db_prep(r->db, "SELECT bank_id FROM questions WHERE id=?");
    db_bind_int(q, 1, qid);
    if (q && db_step(q) == SQLITE_ROW)
        qbank = db_col_int(q, 0);
    db_finalize(q);
    if (!qbank || qbank != bank_id) {
        json_free(j);
        res_error(res, 422, "wrong_bank", "题目不属于当前练习题库");
        return;
    }
    char *answer_json = json_dump(answer);
    char *qjson = question_json_by_id(r->db, qid);
    if (!qjson) {
        free(answer_json);
        json_free(j);
        res_error(res, 404, "not_found", "题目不存在");
        return;
    }
    Json *question = json_parse(qjson, strlen(qjson), NULL);
    if (!question) {
        free(qjson);
        free(answer_json);
        json_free(j);
        res_error(res, 500, "server_error", "题目数据损坏");
        return;
    }
    QType t = qtype_parse(jstr(question, "type", ""));
    Json *correct_answer = jobj_get(question, "answer");
    const char *explanation = jstr(question, "explanation", "");

    /* idempotency: replay existing submission */
    if (client_id && *client_id) {
        Prep *ex = db_prep(r->db,
                           "SELECT id,is_correct,graded_by FROM attempts WHERE user_id=? AND client_submission_id=?");
        db_bind_int(ex, 1, r->user->id);
        db_bind_text(ex, 2, client_id);
        if (ex && db_step(ex) == SQLITE_ROW) {
            long long aid = db_col_int(ex, 0);
            int correct = (int)db_col_int(ex, 1);
            char *gb = xstrdup(db_col_text(ex, 2) ? db_col_text(ex, 2) : "rule");
            db_finalize(ex);
            char *ca = json_dump(correct_answer);
            send_grade_response(res, aid, correct, gb, NULL, NULL, ca,
                                explanation, question);
            free(gb);
            free(ca);
            free(qjson);
            free(answer_json);
            json_free(question);
            json_free(j);
            return;
        }
        db_finalize(ex);
    }

    int correct = 0;
    int graded_by_ai = 0;
    char *ai_reason = NULL;
    char *ai_reference = NULL;
    char *ai_err = NULL;

    if (answer_is_empty(answer) && t != QT_SHORT) {
        correct = 0;
    } else if (t == QT_SHORT) {
        AiCred cred;
        memset(&cred, 0, sizeof(cred));
        if (!ai_effective_config(r->db, r->user->id, &cred)) {
            free(qjson);
            free(answer_json);
            json_free(question);
            json_free(j);
            res_error(res, 422, "ai_required", "简答题评分需要先配置 AI 服务");
            return;
        }
        ai_cred_free(&cred);
        int rc = ai_grade_short(r->db, r->user->id, question, answer, &ai_reason, &ai_reference, &ai_err);
        if (rc < 0) {
            free(ai_err);
            free(qjson);
            free(answer_json);
            json_free(question);
            json_free(j);
            res_error(res, 502, "ai_failed", "AI 评分失败，请重试（本次作答未计入记录）");
            return;
        }
        correct = rc;
        graded_by_ai = 1;
    } else if (t == QT_FILL) {
        int rule = grade_rule(t, question, answer);
        if (rule == 1) {
            correct = 1;
        } else {
            AiCred cred;
            memset(&cred, 0, sizeof(cred));
            if (ai_effective_config(r->db, r->user->id, &cred)) {
                ai_cred_free(&cred);
                int rc = ai_grade_fill(r->db, r->user->id, question, answer, &ai_reason, &ai_err);
                if (rc < 0) {
                    free(ai_err);
                    free(qjson);
                    free(answer_json);
                    json_free(question);
                    json_free(j);
                    res_error(res, 502, "ai_failed",
                              "AI 辅助判分失败，请重试（本次作答未计入记录）");
                    return;
                }
                correct = rc;
                graded_by_ai = 1;
            } else {
                correct = 0;
            }
        }
    } else {
        correct = grade_rule(t, question, answer);
        if (correct < 0)
            correct = 0;
    }
    long long attempt_id = 0;
    int rc;
    if (db_begin(r->db) != 0) {
        free(ai_reason);
        free(ai_reference);
        free(qjson);
        free(answer_json);
        json_free(question);
        json_free(j);
        res_error(res, 500, "server_error", "提交失败");
        return;
    }
    rc = record_attempt(r->db, r->user->id, qid, bank_id, 0, sid, answer_json, correct,
                        graded_by_ai ? "ai" : "rule", client_id, &attempt_id);
    if (rc < 0) {
        db_rollback(r->db);
        free(ai_reason);
        free(ai_reference);
        free(qjson);
        free(answer_json);
        json_free(question);
        json_free(j);
        res_error(res, 500, "server_error", "提交失败");
        return;
    }
    if (rc == 0) {
        apply_wrong_state(r->db, r->user->id, qid, correct);
        Prep *u = db_prep(r->db, "UPDATE practice_sessions SET last_active=? WHERE id=?");
        db_bind_int(u, 1, now_s());
        db_bind_int(u, 2, sid);
        db_done(u);
        db_finalize(u);
    }
    db_commit(r->db);

    char *ca = json_dump(correct_answer);
    send_grade_response(res, attempt_id, correct, graded_by_ai ? "ai" : "rule", ai_reason,
                        ai_reference, ca, explanation, question);
    free(ca);
    free(ai_reason);
    free(ai_reference);
    free(qjson);
    free(answer_json);
    json_free(question);
    json_free(j);
}

/* ------------------------------------------------------------------ */
/* wrong book                                                          */
/* ------------------------------------------------------------------ */
static void h_wrongbook_list(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    char *kind = qget(r, "kind");
    const char *k = (kind && strcmp(kind, "derived") == 0) ? "derived" : "normal";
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
    if (size < 1 || size > 200)
        size = 20;
    char *type = qget(r, "type");
    char *bank = qget(r, "bank_id");
    long long bank_id = 0;
    if (bank)
        str_to_ll(bank, &bank_id);
    long long n = user_threshold(r->db, r->user->id);

    Sb where;
    sb_init(&where);
    sb_appendf(&where, " WHERE w.user_id=%lld AND w.kind='%s'", r->user->id, k);
    if (!status || strcmp(status, "all") != 0) {
        if (status && strcmp(status, "mastered") == 0)
            sb_append(&where, " AND w.mastered=1");
        else
            sb_append(&where, " AND w.active=1");
    }
    if (type && qtype_parse(type) != QT_INVALID)
        sb_appendf(&where, " AND q.type='%s'", qtype_name(qtype_parse(type)));
    if (bank_id)
        sb_appendf(&where, " AND q.bank_id=%lld", bank_id);

    Sb sql;
    sb_init(&sql);
    sb_appendf(&sql,
               "SELECT w.id,w.question_id,w.wrong_count,w.last_wrong_at,w.streak_correct,"
               " w.mastered,w.active,q.stem,q.type,q.knowledge_points,q.source_type,"
               " COALESCE(q.origin_question_id,0),o.stem,q.bank_id,"
               " (SELECT COUNT(*) FROM questions d WHERE d.origin_question_id=q.origin_question_id),"
               " COALESCE((SELECT correct_total FROM origin_derived_stats s WHERE s.user_id=w.user_id"
               "  AND s.origin_id=q.origin_question_id),0),"
               " COALESCE((SELECT mastered FROM origin_derived_stats s WHERE s.user_id=w.user_id"
               "  AND s.origin_id=q.origin_question_id),0)"
               " FROM wrong_entries w JOIN questions q ON q.id=w.question_id"
               " LEFT JOIN questions o ON o.id=q.origin_question_id");
    sb_append(&sql, where.p);
    sb_appendf(&sql, " ORDER BY w.updated_at DESC LIMIT %lld OFFSET %lld", size, (page - 1) * size);
    Prep *st = db_prep(r->db, sql.p);
    sb_free(&sql);

    Sb cnt;
    sb_init(&cnt);
    sb_append(&cnt, "SELECT COUNT(*) FROM wrong_entries w JOIN questions q ON q.id=w.question_id");
    sb_append(&cnt, where.p);
    Prep *c = db_prep(r->db, cnt.p);
    sb_free(&cnt);
    sb_free(&where);
    long long total = 0;
    if (c && db_step(c) == SQLITE_ROW)
        total = db_col_int(c, 0);
    db_finalize(c);

    Sb b;
    sb_init(&b);
    sb_appendf(&b, "{\"items\":[");
    int first = 1;
    while (st && db_step(st) == SQLITE_ROW) {
        if (!first)
            sb_putc(&b, ',');
        first = 0;
        sb_appendf(&b, "{\"id\":%lld,\"question_id\":%lld,\"wrong_count\":%lld,"
                       "\"last_wrong_at\":%lld,\"streak_correct\":%lld,\"mastered\":%s,"
                       "\"active\":%s,\"stem\":",
                   db_col_int(st, 0), db_col_int(st, 1), db_col_int(st, 2), db_col_int(st, 3),
                   db_col_int(st, 4), db_col_int(st, 5) ? "true" : "false",
                   db_col_int(st, 6) ? "true" : "false");
        sb_json_str(&b, db_col_text(st, 7));
        sb_append(&b, ",\"type\":");
        sb_json_str(&b, db_col_text(st, 8));
        sb_append(&b, ",\"knowledge_points\":");
        sb_append(&b, db_col_text(st, 9) && *db_col_text(st, 9) ? db_col_text(st, 9) : "[]");
        sb_append(&b, ",\"source_type\":");
        sb_json_str(&b, db_col_text(st, 10));
        sb_appendf(&b, ",\"origin_question_id\":%lld,\"origin_stem\":", db_col_int(st, 11));
        if (db_col_is_null(st, 12))
            sb_append(&b, "null");
        else
            sb_json_str(&b, db_col_text(st, 12));
        sb_appendf(&b, ",\"bank_id\":%lld,\"derived_count\":%lld,\"derived_correct\":%lld,"
                       "\"derived_mastered\":%s,\"threshold\":%lld,\"derived_threshold\":%lld}",
                   db_col_int(st, 13), db_col_int(st, 14), db_col_int(st, 15),
                   db_col_int(st, 16) ? "true" : "false", n, 2 * n);
    }
    db_finalize(st);
    sb_appendf(&b, "],\"total\":%lld,\"page\":%lld,\"page_size\":%lld,\"threshold\":%lld}",
               total, page, size, n);
    res_ok_json(res, b.p);
    sb_free(&b);
    free(kind);
    free(status);
    free(type);
    free(bank);
}

static void h_wrongbook_detail(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    long long id = 0;
    str_to_ll(r->params[0], &id);
    Prep *st = db_prep(r->db,
                       "SELECT w.question_id,w.wrong_count,w.last_wrong_at,w.streak_correct,"
                       " w.mastered,w.active,w.kind FROM wrong_entries w WHERE w.id=? AND w.user_id=?");
    db_bind_int(st, 1, id);
    db_bind_int(st, 2, r->user->id);
    if (!st || db_step(st) != SQLITE_ROW) {
        db_finalize(st);
        res_error(res, 404, "not_found", "错题记录不存在");
        return;
    }
    long long qid = db_col_int(st, 0);
    long long wrong_count = db_col_int(st, 1);
    long long last = db_col_int(st, 2);
    long long streak = db_col_int(st, 3);
    int mastered = (int)db_col_int(st, 4);
    int active = (int)db_col_int(st, 5);
    char *kind = xstrdup(db_col_text(st, 6) ? db_col_text(st, 6) : "normal");
    db_finalize(st);
    char *qjson = question_json_by_id(r->db, qid);
    if (!qjson) {
        res_error(res, 404, "not_found", "题目不存在");
        return;
    }
    long long n = user_threshold(r->db, r->user->id);
    Prep *o = db_prep(r->db,
                      "SELECT correct_total,wrong_total,mastered FROM origin_derived_stats"
                      " WHERE user_id=? AND origin_id=(SELECT origin_question_id FROM questions WHERE id=?)");
    db_bind_int(o, 1, r->user->id);
    db_bind_int(o, 2, qid);
    long long dc = 0, dw = 0, dm = 0;
    if (o && db_step(o) == SQLITE_ROW) {
        dc = db_col_int(o, 0);
        dw = db_col_int(o, 1);
        dm = db_col_int(o, 2);
    }
    db_finalize(o);
    Sb b;
    sb_init(&b);
    sb_appendf(&b, "{\"id\":%lld,\"question_id\":%lld,\"wrong_count\":%lld,\"last_wrong_at\":%lld,"
                   "\"streak_correct\":%lld,\"mastered\":%s,\"active\":%s,\"kind\":",
               id, qid, wrong_count, last, streak, mastered ? "true" : "false",
               active ? "true" : "false");
    sb_json_str(&b, kind);
    free(kind);
    sb_appendf(&b, ",\"threshold\":%lld,\"derived_correct\":%lld,\"derived_wrong\":%lld,"
                   "\"derived_mastered\":%s,\"derived_threshold\":%lld,\"question\":%s}",
               n, dc, dw, dm ? "true" : "false", 2 * n, qjson);
    res_ok_json(res, b.p);
    sb_free(&b);
    free(qjson);
}

static void h_wrongbook_origins(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    long long n = user_threshold(r->db, r->user->id);
    Prep *st = db_prep(r->db,
                       "SELECT s.origin_id,q.stem,s.correct_total,s.wrong_total,s.mastered,"
                       " (SELECT COUNT(*) FROM questions d WHERE d.origin_question_id=s.origin_id)"
                       " FROM origin_derived_stats s JOIN questions q ON q.id=s.origin_id"
                       " WHERE s.user_id=? ORDER BY s.updated_at DESC");
    db_bind_int(st, 1, r->user->id);
    Sb b;
    sb_init(&b);
    sb_append(&b, "{\"items\":[");
    int first = 1;
    while (st && db_step(st) == SQLITE_ROW) {
        if (!first)
            sb_putc(&b, ',');
        first = 0;
        sb_appendf(&b, "{\"origin_id\":%lld,\"stem\":", db_col_int(st, 0));
        sb_json_str(&b, db_col_text(st, 1));
        sb_appendf(&b, ",\"correct_total\":%lld,\"wrong_total\":%lld,\"mastered\":%s,"
                       "\"derived_count\":%lld,\"threshold\":%lld}",
                   db_col_int(st, 2), db_col_int(st, 3), db_col_int(st, 4) ? "true" : "false",
                   db_col_int(st, 5), 2 * n);
    }
    db_finalize(st);
    sb_appendf(&b, "],\"threshold\":%lld}", n);
    res_ok_json(res, b.p);
    sb_free(&b);
}

void practice_register_routes(Router *rt)
{
    router_add(rt, "POST", "/api/practice/sessions", h_session_create);
    router_add(rt, "GET", "/api/practice/sessions/:id/questions", h_session_questions);
    router_add(rt, "POST", "/api/practice/submit", h_practice_submit);
}

void wrongbook_register_routes(Router *rt)
{
    router_add(rt, "GET", "/api/wrongbook", h_wrongbook_list);
    router_add(rt, "GET", "/api/wrongbook/:id", h_wrongbook_detail);
    router_add(rt, "GET", "/api/wrongbook/origins", h_wrongbook_origins);
}
