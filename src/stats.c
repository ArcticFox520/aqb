#include "qb.h"

typedef struct {
    long long submissions;
    long long correct;
    long long distinct_questions;
} Agg;

static long long scalar_ll(Db *db, const char *sql, long long a, long long b, int two)
{
    Prep *st = db_prep(db, sql);
    db_bind_int(st, 1, a);
    if (two)
        db_bind_int(st, 2, b);
    long long v = 0;
    if (st && db_step(st) == SQLITE_ROW)
        v = db_col_int(st, 0);
    db_finalize(st);
    return v;
}

static void add_accuracy(Sb *b, long long correct, long long submissions)
{
    sb_append(b, "\"accuracy\":");
    if (submissions <= 0)
        sb_append(b, "null");
    else
        sb_appendf(b, "%.4f", (double)correct / (double)submissions);
}

static void h_stats(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    long long days = 30;
    long long bank_id = 0;
    char *d = qget(r, "days");
    char *bid = qget(r, "bank_id");
    if (d)
        str_to_ll(d, &days);
    if (bid)
        str_to_ll(bid, &bank_id);
    free(d);
    free(bid);
    if (days < 1)
        days = 1;
    if (days > 365)
        days = 365;
    long long since = now_s() - days * 86400;
    long long uid = r->user->id;

    long long threshold = 3;
    Prep *th = db_prep(r->db, "SELECT wrong_threshold FROM user_settings WHERE user_id=?");
    db_bind_int(th, 1, uid);
    if (th && db_step(th) == SQLITE_ROW)
        threshold = db_col_int(th, 0);
    db_finalize(th);

    char *range = bank_id ? xasprintf(" AND a.bank_id=%lld", bank_id) : xstrdup("");
    char *range_q = bank_id ? xasprintf(" AND q.bank_id=%lld", bank_id) : xstrdup("");

    Agg agg;
    memset(&agg, 0, sizeof(agg));
    {
        char *sql = xasprintf("SELECT COUNT(*),COALESCE(SUM(is_correct),0),COUNT(DISTINCT question_id)"
                              " FROM attempts WHERE user_id=? AND created_at>=?%s", range);
        Prep *st = db_prep(r->db, sql);
        free(sql);
        db_bind_int(st, 1, uid);
        db_bind_int(st, 2, since);
        if (st && db_step(st) == SQLITE_ROW) {
            agg.submissions = db_col_int(st, 0);
            agg.correct = db_col_int(st, 1);
            agg.distinct_questions = db_col_int(st, 2);
        }
        db_finalize(st);
    }
    char *sql = xasprintf(
        "SELECT COUNT(*) FROM wrong_entries w JOIN questions q ON q.id=w.question_id"
        " WHERE w.user_id=? AND w.kind='normal' AND w.active=1%s", range_q);
    long long wrong_normal = scalar_ll(r->db, sql, uid, 0, 0);
    free(sql);
    sql = xasprintf(
        "SELECT COUNT(*) FROM wrong_entries w JOIN questions q ON q.id=w.question_id"
        " WHERE w.user_id=? AND w.kind='derived' AND w.active=1%s", range_q);
    long long wrong_derived = scalar_ll(r->db, sql, uid, 0, 0);
    free(sql);
    long long mastered_normal = scalar_ll(
        r->db, "SELECT COUNT(*) FROM wrong_entries WHERE user_id=? AND kind='normal' AND mastered=1",
        uid, 0, 0);
    long long mastered_groups = scalar_ll(
        r->db, "SELECT COUNT(*) FROM origin_derived_stats WHERE user_id=? AND mastered=1", uid, 0, 0);

    Sb b;
    sb_init(&b);
    sb_append(&b, "{\"summary\":{");
    sb_appendf(&b, "\"submissions\":%lld,\"correct\":%lld,\"distinct_questions\":%lld,",
               agg.submissions, agg.correct, agg.distinct_questions);
    add_accuracy(&b, agg.correct, agg.submissions);
    sb_appendf(&b, ",\"wrong_normal\":%lld,\"wrong_derived\":%lld,\"mastered_normal\":%lld,"
                   "\"mastered_derived_groups\":%lld,\"threshold\":%lld,\"days\":%lld",
               wrong_normal, wrong_derived, mastered_normal, mastered_groups, threshold, days);
    sb_append(&b, "},\"by_type\":[");

    sql = xasprintf(
        "SELECT q.type,COUNT(*),COALESCE(SUM(a.is_correct),0),"
        " (SELECT COUNT(*) FROM wrong_entries w2 WHERE w2.user_id=a.user_id AND w2.active=1"
        "  AND w2.question_id IN (SELECT id FROM questions q2 WHERE q2.bank_id=q.bank_id))"
        " FROM attempts a JOIN questions q ON q.id=a.question_id"
        " WHERE a.user_id=? AND a.created_at>=?%s GROUP BY q.type", range_q);
    Prep *st = db_prep(r->db, sql);
    free(sql);
    db_bind_int(st, 1, uid);
    db_bind_int(st, 2, since);
    int first = 1;
    while (st && db_step(st) == SQLITE_ROW) {
        if (!first)
            sb_putc(&b, ',');
        first = 0;
        sb_append(&b, "{\"type\":");
        sb_json_str(&b, db_col_text(st, 0));
        sb_appendf(&b, ",\"submissions\":%lld,\"correct\":%lld,\"wrong\":%lld}",
                   db_col_int(st, 1), db_col_int(st, 2), db_col_int(st, 3));
    }
    db_finalize(st);
    sb_append(&b, "],\"by_knowledge\":[");

    sql = xasprintf(
        "SELECT j.value,COUNT(*) FROM wrong_entries w JOIN questions q ON q.id=w.question_id,"
        " json_each(q.knowledge_points) j WHERE w.user_id=? AND w.active=1%s"
        " GROUP BY j.value ORDER BY COUNT(*) DESC LIMIT 30", range_q);
    st = db_prep(r->db, sql);
    free(sql);
    db_bind_int(st, 1, uid);
    first = 1;
    while (st && db_step(st) == SQLITE_ROW) {
        if (!first)
            sb_putc(&b, ',');
        first = 0;
        sb_append(&b, "{\"name\":");
        sb_json_str(&b, db_col_text(st, 0));
        sb_appendf(&b, ",\"wrong\":%lld}", db_col_int(st, 1));
    }
    db_finalize(st);
    sb_append(&b, "],\"by_bank\":[");

    sql = xasprintf(
        "SELECT b.id,b.name,COUNT(*),COALESCE(SUM(a.is_correct),0),"
        " (SELECT COUNT(*) FROM wrong_entries w WHERE w.user_id=a.user_id AND w.active=1"
        "  AND w.question_id IN (SELECT id FROM questions q3 WHERE q3.bank_id=b.id))"
        " FROM attempts a JOIN banks b ON b.id=a.bank_id"
        " WHERE a.user_id=? AND a.created_at>=?%s GROUP BY b.id ORDER BY COUNT(*) DESC", range_q);
    st = db_prep(r->db, sql);
    free(sql);
    db_bind_int(st, 1, uid);
    db_bind_int(st, 2, since);
    first = 1;
    while (st && db_step(st) == SQLITE_ROW) {
        if (!first)
            sb_putc(&b, ',');
        first = 0;
        sb_appendf(&b, "{\"bank_id\":%lld,\"name\":", db_col_int(st, 0));
        sb_json_str(&b, db_col_text(st, 1));
        sb_appendf(&b, ",\"submissions\":%lld,\"correct\":%lld,\"wrong\":%lld}",
                   db_col_int(st, 2), db_col_int(st, 3), db_col_int(st, 4));
    }
    db_finalize(st);
    sb_append(&b, "],\"daily\":[");

    sql = xasprintf(
        "SELECT strftime('%%Y-%%m-%%d', a.created_at, 'unixepoch', 'localtime'),COUNT(*),"
        " COALESCE(SUM(a.is_correct),0) FROM attempts a WHERE a.user_id=? AND a.created_at>=?%s"
        " GROUP BY 1 ORDER BY 1", range);
    st = db_prep(r->db, sql);
    free(sql);
    db_bind_int(st, 1, uid);
    db_bind_int(st, 2, since);
    first = 1;
    while (st && db_step(st) == SQLITE_ROW) {
        if (!first)
            sb_putc(&b, ',');
        first = 0;
        sb_append(&b, "{\"date\":");
        sb_json_str(&b, db_col_text(st, 0));
        sb_appendf(&b, ",\"submissions\":%lld,\"correct\":%lld,\"accuracy\":%.4f}",
                   db_col_int(st, 1), db_col_int(st, 2),
                   db_col_int(st, 1) ? (double)db_col_int(st, 2) / (double)db_col_int(st, 1) : 0.0);
    }
    db_finalize(st);

    /* derived independent stats + aggregated by origin bank */
    long long deriv_sub = 0, deriv_correct = 0;
    st = db_prep(r->db,
                 "SELECT COUNT(*),COALESCE(SUM(a.is_correct),0) FROM attempts a"
                 " JOIN questions q ON q.id=a.question_id WHERE a.user_id=?"
                 " AND q.source_type='ai_derived' AND a.created_at>=?");
    db_bind_int(st, 1, uid);
    db_bind_int(st, 2, since);
    if (st && db_step(st) == SQLITE_ROW) {
        deriv_sub = db_col_int(st, 0);
        deriv_correct = db_col_int(st, 1);
    }
    db_finalize(st);
    sb_appendf(&b, "],\"derived\":{\"submissions\":%lld,\"correct\":%lld,", deriv_sub,
               deriv_correct);
    add_accuracy(&b, deriv_correct, deriv_sub);
    sb_append(&b, ",\"origin_banks\":[");
    st = db_prep(r->db,
                 "SELECT b.id,b.name,COUNT(*),COALESCE(SUM(a.is_correct),0) FROM attempts a"
                 " JOIN questions q ON q.id=a.question_id"
                 " JOIN questions o ON o.id=q.origin_question_id"
                 " JOIN banks b ON b.id=o.bank_id"
                 " WHERE a.user_id=? AND q.source_type='ai_derived' AND a.created_at>=?"
                 " GROUP BY b.id ORDER BY COUNT(*) DESC");
    db_bind_int(st, 1, uid);
    db_bind_int(st, 2, since);
    first = 1;
    while (st && db_step(st) == SQLITE_ROW) {
        if (!first)
            sb_putc(&b, ',');
        first = 0;
        sb_appendf(&b, "{\"bank_id\":%lld,\"name\":", db_col_int(st, 0));
        sb_json_str(&b, db_col_text(st, 1));
        sb_appendf(&b, ",\"submissions\":%lld,\"correct\":%lld}",
                   db_col_int(st, 2), db_col_int(st, 3));
    }
    db_finalize(st);
    sb_append(&b, "]},\"origins\":[");
    st = db_prep(r->db,
                 "SELECT s.origin_id,q.stem,s.correct_total,s.wrong_total,s.mastered"
                 " FROM origin_derived_stats s JOIN questions q ON q.id=s.origin_id"
                 " WHERE s.user_id=? ORDER BY s.updated_at DESC LIMIT 20");
    db_bind_int(st, 1, uid);
    first = 1;
    while (st && db_step(st) == SQLITE_ROW) {
        if (!first)
            sb_putc(&b, ',');
        first = 0;
        sb_appendf(&b, "{\"origin_id\":%lld,\"stem\":", db_col_int(st, 0));
        sb_json_str(&b, db_col_text(st, 1));
        sb_appendf(&b, ",\"correct_total\":%lld,\"wrong_total\":%lld,\"mastered\":%s,"
                       "\"threshold\":%lld}",
                   db_col_int(st, 2), db_col_int(st, 3), db_col_int(st, 4) ? "true" : "false",
                   2 * threshold);
    }
    db_finalize(st);
    sb_append(&b, "],\"exams\":{");
    char *esql = bank_id ? xasprintf("SELECT COUNT(*),COALESCE(AVG(CASE WHEN total>0"
                                     " THEN 100.0*correct_count/total ELSE 0 END),0)"
                                     " FROM exams WHERE user_id=? AND status='submitted'"
                                     " AND started_at>=? AND bank_id=%lld", bank_id)
                         : xasprintf("SELECT COUNT(*),COALESCE(AVG(CASE WHEN total>0"
                                     " THEN 100.0*correct_count/total ELSE 0 END),0)"
                                     " FROM exams WHERE user_id=? AND status='submitted'"
                                     " AND started_at>=?");
    st = db_prep(r->db, esql);
    free(esql);
    db_bind_int(st, 1, uid);
    db_bind_int(st, 2, since);
    {
        long long cnt = 0;
        double avg = 0;
        if (st && db_step(st) == SQLITE_ROW) {
            cnt = db_col_int(st, 0);
            avg = sqlite3_column_double(st, 1);
        }
        db_finalize(st);
        sb_appendf(&b, "\"count\":%lld,\"avg_score\":%.2f", cnt, avg);
    }
    sb_append(&b, "}}");
    res_ok_json(res, b.p);
    sb_free(&b);
    free(range);
    free(range_q);
}

static void h_admin_overview(HttpReq *r, HttpRes *res)
{
    if (!auth_require_admin(r, res))
        return;
    long long users = scalar_ll(r->db, "SELECT COUNT(*) FROM users", 0, 0, 0);
    long long active_users = scalar_ll(r->db, "SELECT COUNT(*) FROM users WHERE status='active'", 0, 0, 0);
    long long banks = scalar_ll(r->db, "SELECT COUNT(*) FROM banks", 0, 0, 0);
    long long questions = scalar_ll(r->db, "SELECT COUNT(*) FROM questions", 0, 0, 0);
    long long attempts = scalar_ll(r->db, "SELECT COUNT(*) FROM attempts", 0, 0, 0);
    long long appeals = scalar_ll(r->db, "SELECT COUNT(*) FROM appeals WHERE status='pending'", 0, 0, 0);
    long long tasks_running = scalar_ll(
        r->db, "SELECT COUNT(*) FROM ai_tasks WHERE status IN ('pending','running')", 0, 0, 0);
    long long ai_failures = scalar_ll(
        r->db, "SELECT COUNT(*) FROM ai_logs WHERE success=0 AND created_at>?", now_s() - 86400, 0, 0);
    long long events = scalar_ll(r->db, "SELECT COUNT(*) FROM events WHERE created_at>?",
                                 now_s() - 7 * 86400, 0, 0);
    Sb b;
    sb_init(&b);
    sb_appendf(&b, "{\"users\":%lld,\"active_users\":%lld,\"banks\":%lld,\"questions\":%lld,"
                   "\"attempts\":%lld,\"pending_appeals\":%lld,\"tasks_running\":%lld,"
                   "\"ai_failures_24h\":%lld,\"events_7d\":%lld}",
               users, active_users, banks, questions, attempts, appeals, tasks_running,
               ai_failures, events);
    res_ok_json(res, b.p);
    sb_free(&b);
}

void stats_register_routes(Router *rt)
{
    router_add(rt, "GET", "/api/stats", h_stats);
    router_add(rt, "GET", "/api/admin/overview", h_admin_overview);
}
