#include "qb.h"

#include <ctype.h>
#include <math.h>

/* ------------------------------------------------------------------ */
/* small helpers                                                       */
/* ------------------------------------------------------------------ */
static int is_admin(HttpReq *r)
{
    return r->user && str_ieq(r->user->role, "admin");
}

static Json *jstr_new(const char *s)
{
    Json *v = xcalloc(1, sizeof(*v));
    v->t = J_STR;
    v->s = xstrdup(s ? s : "");
    v->slen = strlen(v->s);
    return v;
}

int bank_is_owned(Db *db, long long bank_id, long long user_id, int admin)
{
    Prep *st = db_prep(db, "SELECT user_id FROM banks WHERE id=?");
    db_bind_int(st, 1, bank_id);
    int ok = 0;
    if (st && db_step(st) == SQLITE_ROW)
        ok = admin || db_col_int(st, 0) == user_id;
    db_finalize(st);
    return ok;
}

int question_owned(Db *db, long long qid, long long user_id, int admin)
{
    Prep *st = db_prep(db, "SELECT user_id FROM questions WHERE id=?");
    db_bind_int(st, 1, qid);
    int ok = 0;
    if (st && db_step(st) == SQLITE_ROW)
        ok = admin || db_col_int(st, 0) == user_id;
    db_finalize(st);
    return ok;
}

static long long param_id(HttpReq *r, int idx)
{
    long long v = 0;
    if (idx < r->nparams && r->params[idx])
        str_to_ll(r->params[idx], &v);
    return v;
}

static void page_params(HttpReq *r, long long *page, long long *size)
{
    char *p = qget(r, "page");
    char *s = qget(r, "page_size");
    long long pv = 1, sv = 20;
    if (p && !str_to_ll(p, &pv))
        pv = 1;
    if (s && !str_to_ll(s, &sv))
        sv = 20;
    if (pv < 1)
        pv = 1;
    if (sv < 1)
        sv = 1;
    if (sv > 200)
        sv = 200;
    *page = pv;
    *size = sv;
    free(p);
    free(s);
}

QType qtype_parse(const char *s)
{
    if (!s)
        return QT_INVALID;
    if (strcmp(s, "single") == 0)
        return QT_SINGLE;
    if (strcmp(s, "multi") == 0)
        return QT_MULTI;
    if (strcmp(s, "judge") == 0)
        return QT_JUDGE;
    if (strcmp(s, "fill") == 0)
        return QT_FILL;
    if (strcmp(s, "short") == 0)
        return QT_SHORT;
    return QT_INVALID;
}

const char *qtype_name(QType t)
{
    switch (t) {
    case QT_SINGLE: return "single";
    case QT_MULTI: return "multi";
    case QT_JUDGE: return "judge";
    case QT_FILL: return "fill";
    case QT_SHORT: return "short";
    default: return "";
    }
}

/* ------------------------------------------------------------------ */
/* fill-answer normalization                                           */
/* ------------------------------------------------------------------ */
static unsigned utf8_decode(const char *s, size_t len, size_t *used)
{
    const unsigned char *p = (const unsigned char *)s;
    if (!len) {
        *used = 0;
        return 0;
    }
    if (p[0] < 0x80) {
        *used = 1;
        return p[0];
    }
    if ((p[0] & 0xE0) == 0xC0 && len >= 2) {
        *used = 2;
        return ((unsigned)(p[0] & 0x1F) << 6) | (p[1] & 0x3F);
    }
    if ((p[0] & 0xF0) == 0xE0 && len >= 3) {
        *used = 3;
        return ((unsigned)(p[0] & 0x0F) << 12) | ((unsigned)(p[1] & 0x3F) << 6) |
               (p[2] & 0x3F);
    }
    if ((p[0] & 0xF8) == 0xF0 && len >= 4) {
        *used = 4;
        return ((unsigned)(p[0] & 0x07) << 18) | ((unsigned)(p[1] & 0x3F) << 12) |
               ((unsigned)(p[2] & 0x3F) << 6) | (p[3] & 0x3F);
    }
    *used = 1;
    return p[0];
}

static void utf8_encode(Sb *b, unsigned cp)
{
    if (cp < 0x80) {
        sb_putc(b, (char)cp);
    } else if (cp < 0x800) {
        sb_putc(b, (char)(0xC0 | (cp >> 6)));
        sb_putc(b, (char)(0x80 | (cp & 0x3F)));
    } else if (cp < 0x10000) {
        sb_putc(b, (char)(0xE0 | (cp >> 12)));
        sb_putc(b, (char)(0x80 | ((cp >> 6) & 0x3F)));
        sb_putc(b, (char)(0x80 | (cp & 0x3F)));
    } else {
        sb_putc(b, (char)(0xF0 | (cp >> 18)));
        sb_putc(b, (char)(0x80 | ((cp >> 12) & 0x3F)));
        sb_putc(b, (char)(0x80 | ((cp >> 6) & 0x3F)));
        sb_putc(b, (char)(0x80 | (cp & 0x3F)));
    }
}

static char *normalize_text(const char *s, int case_sensitive)
{
    Sb b;
    sb_init(&b);
    size_t len = s ? strlen(s) : 0;
    size_t i = 0;
    int last_space = 0;
    while (i < len) {
        size_t used = 0;
        unsigned cp = utf8_decode(s + i, len - i, &used);
        i += used;
        if (cp == 0x3000 || cp == 0x00A0)
            cp = ' ';
        if (cp >= 0xFF01 && cp <= 0xFF5E)
            cp = cp - 0xFEE0;
        if (cp == 0x200B || cp == 0xFEFF)
            continue;
        if (cp < 0x80 && isspace((int)cp)) {
            if (b.len && !last_space)
                sb_putc(&b, ' ');
            last_space = 1;
            continue;
        }
        last_space = 0;
        switch (cp) {
        case 0xFF0C: cp = ','; break;
        case 0x3002: cp = '.'; break;
        case 0xFF1B: cp = ';'; break;
        case 0xFF1A: cp = ':'; break;
        case 0xFF01: cp = '!'; break;
        case 0xFF1F: cp = '?'; break;
        case 0xFF08: cp = '('; break;
        case 0xFF09: cp = ')'; break;
        case 0x3010: cp = '['; break;
        case 0x3011: cp = ']'; break;
        case 0x300A: cp = '<'; break;
        case 0x300B: cp = '>'; break;
        case 0x3001: cp = ','; break;
        case 0x201C: case 0x201D: cp = '"'; break;
        case 0x2018: case 0x2019: cp = '\''; break;
        case 0x2014: case 0x2013: cp = '-'; break;
        case 0x2026: sb_append(&b, "..."); continue;
        case 0x00B7: cp = '.'; break;
        default: break;
        }
        if (!case_sensitive && cp < 0x80 && isalpha((int)cp))
            cp = (unsigned)tolower((int)cp);
        utf8_encode(&b, cp);
    }
    while (b.len && b.p[b.len - 1] == ' ')
        b.p[--b.len] = '\0';
    if (!b.p)
        return xstrdup("");
    return b.p;
}

static int punct_char(char c)
{
    return c == ' ' || c == ',' || c == '.' || c == ';' || c == ':' || c == '!' ||
           c == '?' || c == '(' || c == ')' || c == '[' || c == ']' || c == '<' ||
           c == '>' || c == '"' || c == '\'' || c == '-' || c == '/' || c == '\\';
}

static int text_equal(const char *a, const char *b, int case_sensitive)
{
    char *na = normalize_text(a, case_sensitive);
    char *nb = normalize_text(b, case_sensitive);
    int eq = strcmp(na, nb) == 0;
    if (!eq) {
        Sb sa, sb;
        sb_init(&sa);
        sb_init(&sb);
        for (const char *p = na; *p; p++)
            if (!punct_char(*p))
                sb_putc(&sa, *p);
        for (const char *p = nb; *p; p++)
            if (!punct_char(*p))
                sb_putc(&sb, *p);
        eq = sa.len > 0 && sb.len > 0 && strcmp(sa.p, sb.p) == 0;
        sb_free(&sa);
        sb_free(&sb);
    }
    free(na);
    free(nb);
    return eq;
}

/* ------------------------------------------------------------------ */
/* grading                                                             */
/* ------------------------------------------------------------------ */
static const char *ans_str(const Json *a, const char *key)
{
    Json *v = jobj_get(a, key);
    return v && v->t == J_STR ? v->s : NULL;
}

static int str_in_array(const Json *arr, const char *s)
{
    for (size_t i = 0; i < jlen(arr); i++) {
        Json *v = jidx(arr, i);
        if (v && v->t == J_STR && strcmp(v->s, s) == 0)
            return 1;
    }
    return 0;
}

static int grade_multi(Json *correct, Json *ans)
{
    Json *ca = jarr(correct, "choices");
    Json *ua = jarr(ans, "choices");
    if (!ca || !ua)
        return 0;
    if (jlen(ca) == 0 || jlen(ca) != jlen(ua))
        return 0;
    for (size_t i = 0; i < jlen(ca); i++) {
        Json *v = jidx(ca, i);
        if (!v || v->t != J_STR || !str_in_array(ua, v->s))
            return 0;
    }
    for (size_t i = 0; i < jlen(ua); i++) {
        Json *v = jidx(ua, i);
        if (!v || v->t != J_STR || !str_in_array(ca, v->s))
            return 0;
    }
    return 1;
}

int answer_is_empty(Json *answer)
{
    if (!answer || answer->t != J_OBJ)
        return 1;
    const char *choice = ans_str(answer, "choice");
    if (choice && *choice)
        return 0;
    Json *choices = jarr(answer, "choices");
    if (choices && jlen(choices) > 0)
        return 0;
    Json *v = jobj_get(answer, "value");
    if (v && v->t == J_BOOL)
        return 0;
    Json *blanks = jarr(answer, "blanks");
    if (blanks) {
        for (size_t i = 0; i < jlen(blanks); i++) {
            Json *b = jidx(blanks, i);
            if (b && b->t == J_STR && *b->s)
                return 0;
        }
    }
    const char *text = ans_str(answer, "text");
    if (text && *text)
        return 0;
    return 1;
}

static int grade_fill(Json *q, Json *ans)
{
    Json *correct = jobj_get(q, "answer");
    if (!correct || correct->t != J_OBJ)
        return 0;
    Json *cblanks = jarr(correct, "blanks");
    Json *ublanks = jarr(ans, "blanks");
    int case_sensitive = jbool(correct, "case_sensitive", 0);
    if (!cblanks)
        return 0;
    size_t n = jlen(cblanks);
    if (n == 0)
        return 0;
    if (!ublanks || jlen(ublanks) < n)
        return 0;
    for (size_t i = 0; i < n; i++) {
        Json *acc = jidx(cblanks, i);
        Json *uv = jidx(ublanks, i);
        const char *uval = (uv && uv->t == J_STR) ? uv->s : "";
        int matched = 0;
        if (acc && acc->t == J_STR) {
            matched = text_equal(uval, acc->s, case_sensitive);
        } else if (acc && acc->t == J_ARR) {
            for (size_t k = 0; k < jlen(acc) && !matched; k++) {
                Json *av = jidx(acc, k);
                if (av && av->t == J_STR)
                    matched = text_equal(uval, av->s, case_sensitive);
            }
        }
        if (!matched)
            return 0;
    }
    return 1;
}

int grade_rule(QType t, Json *q, Json *answer)
{
    Json *correct = jobj_get(q, "answer");
    if (!correct || correct->t != J_OBJ)
        return 0;
    switch (t) {
    case QT_SINGLE: {
        const char *c = ans_str(correct, "choice");
        const char *a = ans_str(answer, "choice");
        if (!a || !*a || !c)
            return 0;
        return strcasecmp(c, a) == 0;
    }
    case QT_MULTI:
        return grade_multi(correct, answer);
    case QT_JUDGE: {
        Json *c = jobj_get(correct, "value");
        Json *a = jobj_get(answer, "value");
        if (!c || !a || c->t != J_BOOL || a->t != J_BOOL)
            return 0;
        return c->b == a->b;
    }
    case QT_FILL:
        return grade_fill(q, answer);
    case QT_SHORT:
        return -1;
    default:
        return 0;
    }
}

/* ------------------------------------------------------------------ */
/* cascade helpers                                                     */
/* ------------------------------------------------------------------ */
static void delete_attempts_for_questions(Db *db, const char *idlist)
{
    char *sql = xasprintf("DELETE FROM attempts WHERE question_id IN (%s)", idlist);
    db_exec(db, sql);
    free(sql);
    sql = xasprintf("DELETE FROM wrong_entries WHERE question_id IN (%s)", idlist);
    db_exec(db, sql);
    free(sql);
    sql = xasprintf("DELETE FROM appeals WHERE question_id IN (%s)", idlist);
    db_exec(db, sql);
    free(sql);
}

static char *question_family_ids(Db *db, long long qid)
{
    Sb b;
    sb_init(&b);
    sb_appendf(&b, "%lld", qid);
    Prep *st = db_prep(db, "SELECT id FROM questions WHERE origin_question_id=?");
    db_bind_int(st, 1, qid);
    while (st && db_step(st) == SQLITE_ROW)
        sb_appendf(&b, ",%lld", db_col_int(st, 0));
    db_finalize(st);
    if (!b.p)
        return xstrdup("0");
    return b.p;
}

void question_reset_history(Db *db, long long qid)
{
    char *ids = question_family_ids(db, qid);
    delete_attempts_for_questions(db, ids);
    free(ids);
    Prep *st = db_prep(db, "DELETE FROM origin_derived_stats WHERE origin_id=?");
    db_bind_int(st, 1, qid);
    db_done(st);
    db_finalize(st);
}

int question_delete_cascade(Db *db, long long qid)
{
    question_reset_history(db, qid);
    Prep *st = db_prep(db, "DELETE FROM questions WHERE id=?");
    db_bind_int(st, 1, qid);
    int ok = db_done(st);
    db_finalize(st);
    return ok;
}

int bank_delete_cascade(Db *db, long long bank_id)
{
    Sb ids;
    sb_init(&ids);
    Prep *st = db_prep(db, "SELECT id FROM questions WHERE bank_id=?");
    db_bind_int(st, 1, bank_id);
    while (st && db_step(st) == SQLITE_ROW) {
        long long qid = db_col_int(st, 0);
        if (ids.len)
            sb_putc(&ids, ',');
        sb_appendf(&ids, "%lld", qid);
        Prep *d = db_prep(db, "SELECT id FROM questions WHERE origin_question_id=?");
        db_bind_int(d, 1, qid);
        while (d && db_step(d) == SQLITE_ROW) {
            sb_appendf(&ids, ",%lld", db_col_int(d, 0));
        }
        db_finalize(d);
    }
    db_finalize(st);
    if (ids.p) {
        delete_attempts_for_questions(db, ids.p);
        char *sql = xasprintf("DELETE FROM origin_derived_stats WHERE origin_id IN (%s)", ids.p);
        db_exec(db, sql);
        free(sql);
    }
    char *sql = xasprintf("DELETE FROM exams WHERE bank_id=%lld", bank_id);
    db_exec(db, sql);
    free(sql);
    sb_free(&ids);
    st = db_prep(db, "DELETE FROM banks WHERE id=?");
    db_bind_int(st, 1, bank_id);
    int ok = db_done(st);
    db_finalize(st);
    return ok;
}

void user_delete_cascade(Db *db, long long user_id)
{
    /* Most data cascades via foreign keys from users.  Derived questions are
     * removed together with owned banks; attempts/states vanish with users. */
    Prep *st = db_prep(db, "DELETE FROM users WHERE id=?");
    db_bind_int(st, 1, user_id);
    db_done(st);
    db_finalize(st);
}

/* ------------------------------------------------------------------ */
/* question serialization                                              */
/* ------------------------------------------------------------------ */
static void append_question_json(Sb *b, Prep *st, int include_origin)
{
    long long qid = db_col_int(st, 0);
    long long bank_id = db_col_int(st, 1);
    const char *type = db_col_text(st, 2);
    const char *stem = db_col_text(st, 3);
    const char *options = db_col_text(st, 4);
    const char *answer = db_col_text(st, 5);
    const char *expl = db_col_text(st, 6);
    const char *kp = db_col_text(st, 7);
    const char *source = db_col_text(st, 8);
    long long origin = db_col_int(st, 9);
    const char *criteria = db_col_text(st, 10);
    long long case_sensitive = db_col_int(st, 11);
    long long created = db_col_int(st, 12);
    long long updated = db_col_int(st, 13);
    const char *bank_name = db_col_text(st, 14);

    sb_appendf(b, "{\"id\":%lld,\"bank_id\":%lld,\"type\":", qid, bank_id);
    sb_json_str(b, type ? type : "single");
    sb_append(b, ",\"stem\":");
    sb_json_str(b, stem ? stem : "");
    sb_append(b, ",\"options\":");
    sb_append(b, options && *options ? options : "[]");
    sb_append(b, ",\"answer\":");
    sb_append(b, answer && *answer ? answer : "{}");
    sb_append(b, ",\"explanation\":");
    sb_json_str(b, expl ? expl : "");
    sb_append(b, ",\"knowledge_points\":");
    sb_append(b, kp && *kp ? kp : "[]");
    sb_append(b, ",\"source_type\":");
    sb_json_str(b, source ? source : "manual");
    sb_appendf(b, ",\"origin_question_id\":%lld", origin);
    sb_append(b, ",\"grading_criteria\":");
    sb_json_str(b, criteria ? criteria : "");
    sb_appendf(b, ",\"case_sensitive\":%s", case_sensitive ? "true" : "false");
    sb_appendf(b, ",\"created_at\":%lld,\"updated_at\":%lld,\"bank_name\":", created, updated);
    sb_json_str(b, bank_name ? bank_name : "");
    if (include_origin) {
        sb_append(b, ",\"origin_stem\":");
        if (db_col_is_null(st, 15))
            sb_append(b, "null");
        else
            sb_json_str(b, db_col_text(st, 15));
        sb_appendf(b, ",\"derived_count\":%lld", db_col_int(st, 16));
    }
    sb_append(b, "}");
}

static const char *QUESTION_SELECT =
    "SELECT q.id,q.bank_id,q.type,q.stem,q.options,q.answer,q.explanation,"
    " q.knowledge_points,q.source_type,COALESCE(q.origin_question_id,0),q.grading_criteria,"
    " q.case_sensitive,q.created_at,q.updated_at,b.name,o.stem,"
    " (SELECT COUNT(*) FROM questions d WHERE d.origin_question_id=q.id)"
    " FROM questions q JOIN banks b ON b.id=q.bank_id"
    " LEFT JOIN questions o ON o.id=q.origin_question_id";

char *question_json_by_id(Db *db, long long qid)
{
    char *sql = xasprintf("%s WHERE q.id=?", QUESTION_SELECT);
    Prep *st = db_prep(db, sql);
    free(sql);
    db_bind_int(st, 1, qid);
    char *out = NULL;
    if (st && db_step(st) == SQLITE_ROW) {
        Sb b;
        sb_init(&b);
        append_question_json(&b, st, 1);
        out = b.p;
    }
    db_finalize(st);
    return out;
}

/* ------------------------------------------------------------------ */
/* validation                                                          */
/* ------------------------------------------------------------------ */
static Json *parse_options(Json *opts, QType t, char **err)
{
    if (t != QT_SINGLE && t != QT_MULTI)
        return json_arr_new();
    if (!opts || opts->t != J_ARR || jlen(opts) < 2 || jlen(opts) > 10) {
        *err = xstrdup("选项数量需为 2-10 个");
        return NULL;
    }
    Json *out = json_arr_new();
    for (size_t i = 0; i < jlen(opts); i++) {
        Json *v = jidx(opts, i);
        Json *item = json_obj_new();
        if (v && v->t == J_STR) {
            if (i >= 26) {
                json_free(item);
                json_free(out);
                *err = xstrdup("选项过多");
                return NULL;
            }
            char key[4] = {(char)('A' + (int)i), 0, 0, 0};
            if (!*v->s || strlen(v->s) > 2000) {
                json_free(item);
                json_free(out);
                *err = xstrdup("选项内容无效");
                return NULL;
            }
            json_obj_set_str(item, "key", key);
            json_obj_set_str(item, "text", v->s);
        } else if (v && v->t == J_OBJ) {
            const char *k = jstr(v, "key", NULL);
            const char *txt = jstr(v, "text", NULL);
            if (!k || !*k || !txt || !*txt || strlen(txt) > 2000 || strlen(k) > 3) {
                json_free(item);
                json_free(out);
                *err = xstrdup("选项内容无效");
                return NULL;
            }
            for (size_t j = 0; j < jlen(out); j++) {
                Json *prev = jidx(out, j);
                if (prev && str_ieq(jstr(prev, "key", ""), k)) {
                    json_free(item);
                    json_free(out);
                    *err = xstrdup("选项标识重复");
                    return NULL;
                }
            }
            json_obj_set_str(item, "key", k);
            json_obj_set_str(item, "text", txt);
        } else {
            json_free(item);
            json_free(out);
            *err = xstrdup("选项格式错误");
            return NULL;
        }
        json_arr_push(out, item);
    }
    return out;
}

static char *canonical_choice(Json *opts, const char *key)
{
    for (size_t i = 0; i < jlen(opts); i++) {
        Json *v = jidx(opts, i);
        const char *k = jstr(v, "key", "");
        if (str_ieq(k, key))
            return xstrdup(k);
    }
    return NULL;
}

/* Validate and canonicalize a question payload.  Returns an object with
 * type/stem/options/answer/explanation/knowledge_points/grading_criteria/
 * case_sensitive or NULL with *err set. */
Json *validate_question(Json *in, const char *forced_type, char **err)
{
    if (!in || in->t != J_OBJ) {
        *err = xstrdup("题目数据无效");
        return NULL;
    }
    const char *type_s = forced_type ? forced_type : jstr(in, "type", "");
    QType t = qtype_parse(type_s);
    if (t == QT_INVALID) {
        *err = xstrdup("题型无效");
        return NULL;
    }
    const char *stem = jstr(in, "stem", NULL);
    if (!stem || !*stem || strlen(stem) > 20000) {
        *err = xstrdup("题干不能为空且不超过 20000 字符");
        return NULL;
    }
    const char *expl = jstr(in, "explanation", "");
    if (strlen(expl) > 20000) {
        *err = xstrdup("解析不能超过 20000 字符");
        return NULL;
    }
    Json *opts = parse_options(jobj_get(in, "options"), t, err);
    if (!opts)
        return NULL;
    Json *answer_in = jobj_get(in, "answer");
    Json *answer = json_obj_new();

    if (t == QT_SINGLE) {
        const char *c = answer_in ? ans_str(answer_in, "choice") : NULL;
        if (!c && answer_in) {
            Json *cs = jarr(answer_in, "choices");
            Json *first = cs ? jidx(cs, 0) : NULL;
            if (first && first->t == J_STR)
                c = first->s;
        }
        char *canon = c ? canonical_choice(opts, c) : NULL;
        if (!canon) {
            json_free(answer);
            json_free(opts);
            *err = xstrdup("请选择有效的正确答案");
            return NULL;
        }
        json_obj_set_str(answer, "choice", canon);
        free(canon);
    } else if (t == QT_MULTI) {
        Json *cs = answer_in ? jarr(answer_in, "choices") : NULL;
        if (!cs || jlen(cs) == 0) {
            json_free(answer);
            json_free(opts);
            *err = xstrdup("多选题需至少一个正确选项");
            return NULL;
        }
        Json *arr = json_arr_new();
        for (size_t i = 0; i < jlen(cs); i++) {
            Json *v = jidx(cs, i);
            if (!v || v->t != J_STR) {
                json_free(arr);
                json_free(answer);
                json_free(opts);
                *err = xstrdup("正确选项无效");
                return NULL;
            }
            char *canon = canonical_choice(opts, v->s);
            if (!canon) {
                json_free(arr);
                json_free(answer);
                json_free(opts);
                *err = xstrdup("正确选项无效");
                return NULL;
            }
            if (!str_in_array(arr, canon))
                json_arr_push(arr, jstr_new(canon));
            free(canon);
        }
        json_obj_set(answer, "choices", arr);
    } else if (t == QT_JUDGE) {
        Json *v = answer_in ? jobj_get(answer_in, "value") : NULL;
        int val;
        if (v && v->t == J_BOOL) {
            val = v->b;
        } else if (v && v->t == J_STR &&
                   (str_ieq(v->s, "true") || strcmp(v->s, "正确") == 0 || strcmp(v->s, "对") == 0)) {
            val = 1;
        } else if (v && v->t == J_STR &&
                   (str_ieq(v->s, "false") || strcmp(v->s, "错误") == 0 || strcmp(v->s, "错") == 0)) {
            val = 0;
        } else {
            json_free(answer);
            json_free(opts);
            *err = xstrdup("判断题答案需为 true/false");
            return NULL;
        }
        json_obj_set_bool(answer, "value", val);
    } else if (t == QT_FILL) {
        Json *blanks = answer_in ? jarr(answer_in, "blanks") : NULL;
        if (!blanks || jlen(blanks) == 0 || jlen(blanks) > 10) {
            json_free(answer);
            json_free(opts);
            *err = xstrdup("填空题需设置 1-10 个空");
            return NULL;
        }
        Json *clean = json_arr_new();
        for (size_t i = 0; i < jlen(blanks); i++) {
            Json *b = jidx(blanks, i);
            Json *acc = json_arr_new();
            if (b && b->t == J_STR) {
                if (*b->s && strlen(b->s) <= 200)
                    json_arr_push(acc, jstr_new(b->s));
            } else if (b && b->t == J_ARR) {
                for (size_t k = 0; k < jlen(b) && jlen(acc) < 10; k++) {
                    Json *v = jidx(b, k);
                    if (v && v->t == J_STR && *v->s && strlen(v->s) <= 200)
                        json_arr_push(acc, jstr_new(v->s));
                }
            }
            if (jlen(acc) == 0) {
                json_free(acc);
                json_free(clean);
                json_free(answer);
                json_free(opts);
                *err = xstrdup("填空题每个空需至少一个可接受答案");
                return NULL;
            }
            json_arr_push(clean, acc);
        }
        json_obj_set(answer, "blanks", clean);
        json_obj_set_bool(answer, "case_sensitive", jbool(in, "case_sensitive", 0));
    } else if (t == QT_SHORT) {
        const char *ref = answer_in ? ans_str(answer_in, "reference") : NULL;
        if (!ref || !*ref) {
            json_free(answer);
            json_free(opts);
            *err = xstrdup("简答题需提供参考答案");
            return NULL;
        }
        if (strlen(ref) > 20000) {
            json_free(answer);
            json_free(opts);
            *err = xstrdup("参考答案过长");
            return NULL;
        }
        json_obj_set_str(answer, "reference", ref);
    }

    Json *kp_in = jobj_get(in, "knowledge_points");
    Json *kp = json_arr_new();
    if (kp_in && kp_in->t == J_ARR) {
        for (size_t i = 0; i < jlen(kp_in) && jlen(kp) < 20; i++) {
            Json *v = jidx(kp_in, i);
            if (v && v->t == J_STR && *v->s && strlen(v->s) <= 64)
                json_arr_push(kp, jstr_new(v->s));
        }
    } else if (kp_in && kp_in->t == J_STR && *kp_in->s) {
        char *tmp = xstrdup(kp_in->s);
        char *save = NULL;
        for (char *tok = strtok_r(tmp, ",，;；", &save); tok && jlen(kp) < 20;
             tok = strtok_r(NULL, ",，;；", &save)) {
            tok = str_trim(tok);
            if (*tok && strlen(tok) <= 64)
                json_arr_push(kp, jstr_new(tok));
        }
        free(tmp);
    }
    const char *criteria = jstr(in, "grading_criteria", "");
    if (strlen(criteria) > 20000) {
        json_free(kp);
        json_free(answer);
        json_free(opts);
        *err = xstrdup("评分标准过长");
        return NULL;
    }
    Json *out = json_obj_new();
    json_obj_set_str(out, "type", qtype_name(t));
    json_obj_set_str(out, "stem", stem);
    json_obj_set(out, "options", opts);
    json_obj_set(out, "answer", answer);
    json_obj_set_str(out, "explanation", expl);
    json_obj_set(out, "knowledge_points", kp);
    json_obj_set_str(out, "grading_criteria", criteria);
    json_obj_set_bool(out, "case_sensitive", jbool(in, "case_sensitive", 0));
    return out;
}

/* ------------------------------------------------------------------ */
/* bank handlers                                                       */
/* ------------------------------------------------------------------ */
static void h_banks_list(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    int admin = is_admin(r);
    Sb sql;
    sb_init(&sql);
    sb_append(&sql,
              "SELECT b.id,b.name,b.description,b.kind,b.created_at,b.updated_at,u.username,"
              "(SELECT COUNT(*) FROM questions q WHERE q.bank_id=b.id),"
              "(SELECT COUNT(*) FROM wrong_entries w WHERE w.user_id=b.user_id AND w.active=1"
              "  AND w.question_id IN (SELECT id FROM questions x WHERE x.bank_id=b.id))"
              " FROM banks b JOIN users u ON u.id=b.user_id");
    if (!admin)
        sb_appendf(&sql, " WHERE b.user_id=%lld", r->user->id);
    sb_append(&sql, " ORDER BY b.kind='derived', b.updated_at DESC");
    Prep *st = db_prep(r->db, sql.p);
    sb_free(&sql);
    Sb b;
    sb_init(&b);
    sb_append(&b, "[");
    int first = 1;
    while (st && db_step(st) == SQLITE_ROW) {
        if (!first)
            sb_putc(&b, ',');
        first = 0;
        sb_appendf(&b, "{\"id\":%lld,\"name\":", db_col_int(st, 0));
        sb_json_str(&b, db_col_text(st, 1));
        sb_append(&b, ",\"description\":");
        sb_json_str(&b, db_col_text(st, 2));
        sb_append(&b, ",\"kind\":");
        sb_json_str(&b, db_col_text(st, 3));
        sb_appendf(&b, ",\"created_at\":%lld,\"updated_at\":%lld,\"owner\":",
                   db_col_int(st, 4), db_col_int(st, 5));
        sb_json_str(&b, db_col_text(st, 6));
        sb_appendf(&b, ",\"question_count\":%lld,\"wrong_count\":%lld}",
                   db_col_int(st, 7), db_col_int(st, 8));
    }
    db_finalize(st);
    sb_append(&b, "]");
    res_ok_json(res, b.p);
    sb_free(&b);
}

static void h_bank_create(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    Json *j = req_json(r);
    if (!j) {
        res_error(res, 400, "bad_request", "请求格式错误");
        return;
    }
    char *name = xstrdup(str_trim((char *)jstr(j, "name", "")));
    const char *desc = jstr(j, "description", "");
    if (!*name || strlen(name) > 100 || strlen(desc) > 500) {
        free(name);
        json_free(j);
        res_error(res, 422, "invalid_bank", "题库名称需为 1-100 字符，描述不超过 500 字符");
        return;
    }
    Prep *st = db_prep(r->db,
                       "INSERT INTO banks(user_id,name,description,kind,created_at,updated_at)"
                       " VALUES(?,?,?,'normal',?,?)");
    db_bind_int(st, 1, r->user->id);
    db_bind_text(st, 2, name);
    db_bind_text(st, 3, desc);
    db_bind_int(st, 4, now_s());
    db_bind_int(st, 5, now_s());
    int ok = db_done(st);
    db_finalize(st);
    if (!ok) {
        free(name);
        json_free(j);
        res_error(res, 500, "server_error", "创建题库失败");
        return;
    }
    long long id = db_lastid(r->db);
    audit_log(r, "bank_create", "bank", id, "{\"name\":\"\"}");
    Json *out = json_obj_new();
    json_obj_set_int(out, "id", id);
    json_obj_set_str(out, "name", name);
    char *outj = json_dump(out);
    json_free(out);
    res_ok_json(res, outj);
    free(outj);
    free(name);
    json_free(j);
}

static void h_bank_get(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    long long id = param_id(r, 0);
    int admin = is_admin(r);
    if (!bank_is_owned(r->db, id, r->user->id, admin)) {
        res_error(res, 404, "not_found", "题库不存在");
        return;
    }
    Prep *st = db_prep(r->db,
                       "SELECT b.id,b.name,b.description,b.kind,b.created_at,b.updated_at,"
                       " b.user_id,u.username"
                       " FROM banks b JOIN users u ON u.id=b.user_id WHERE b.id=?");
    db_bind_int(st, 1, id);
    if (!st || db_step(st) != SQLITE_ROW) {
        db_finalize(st);
        res_error(res, 404, "not_found", "题库不存在");
        return;
    }
    Sb b;
    sb_init(&b);
    sb_appendf(&b, "{\"id\":%lld,\"name\":", db_col_int(st, 0));
    sb_json_str(&b, db_col_text(st, 1));
    sb_append(&b, ",\"description\":");
    sb_json_str(&b, db_col_text(st, 2));
    sb_append(&b, ",\"kind\":");
    sb_json_str(&b, db_col_text(st, 3));
    sb_appendf(&b, ",\"created_at\":%lld,\"updated_at\":%lld,\"owner_id\":%lld,\"owner\":",
               db_col_int(st, 4), db_col_int(st, 5), db_col_int(st, 6));
    sb_json_str(&b, db_col_text(st, 7));
    sb_append(&b, ",\"counts\":{");
    db_finalize(st);

    const char *types[] = {"single", "multi", "judge", "fill", "short"};
    for (int i = 0; i < 5; i++) {
        Prep *c = db_prep(r->db, "SELECT COUNT(*) FROM questions WHERE bank_id=? AND type=?");
        db_bind_int(c, 1, id);
        db_bind_text(c, 2, types[i]);
        long long n = 0;
        if (c && db_step(c) == SQLITE_ROW)
            n = db_col_int(c, 0);
        db_finalize(c);
        if (i)
            sb_putc(&b, ',');
        sb_appendf(&b, "\"%s\":%lld", types[i], n);
    }
    Prep *wc = db_prep(r->db,
                       "SELECT COUNT(*) FROM wrong_entries w WHERE w.user_id=? AND w.active=1"
                       " AND w.question_id IN (SELECT id FROM questions WHERE bank_id=?)");
    db_bind_int(wc, 1, r->user->id);
    db_bind_int(wc, 2, id);
    long long wrong = 0;
    if (wc && db_step(wc) == SQLITE_ROW)
        wrong = db_col_int(wc, 0);
    db_finalize(wc);
    sb_appendf(&b, ",\"wrong\":%lld}}", wrong);
    res_ok_json(res, b.p);
    sb_free(&b);
}

static void h_bank_update(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    long long id = param_id(r, 0);
    int admin = is_admin(r);
    if (!bank_is_owned(r->db, id, r->user->id, admin)) {
        res_error(res, 404, "not_found", "题库不存在");
        return;
    }
    Json *j = req_json(r);
    if (!j) {
        res_error(res, 400, "bad_request", "请求格式错误");
        return;
    }
    const char *name = jstr(j, "name", NULL);
    const char *desc = jstr(j, "description", NULL);
    if (name) {
        char *t = xstrdup(str_trim((char *)name));
        int bad = !*t || strlen(t) > 100;
        if (!bad) {
            Prep *st = db_prep(r->db, "UPDATE banks SET name=?, updated_at=? WHERE id=?");
            db_bind_text(st, 1, t);
            db_bind_int(st, 2, now_s());
            db_bind_int(st, 3, id);
            db_done(st);
            db_finalize(st);
        }
        free(t);
        if (bad) {
            json_free(j);
            res_error(res, 422, "invalid_name", "题库名称需为 1-100 字符");
            return;
        }
    }
    if (desc) {
        if (strlen(desc) > 500) {
            json_free(j);
            res_error(res, 422, "invalid_description", "描述不超过 500 字符");
            return;
        }
        Prep *st = db_prep(r->db, "UPDATE banks SET description=?, updated_at=? WHERE id=?");
        db_bind_text(st, 1, desc);
        db_bind_int(st, 2, now_s());
        db_bind_int(st, 3, id);
        db_done(st);
        db_finalize(st);
    }
    json_free(j);
    audit_log(r, "bank_update", "bank", id, "{}");
    res_ok_json(res, "{}");
}

static void h_bank_delete(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    long long id = param_id(r, 0);
    int admin = is_admin(r);
    if (!bank_is_owned(r->db, id, r->user->id, admin)) {
        res_error(res, 404, "not_found", "题库不存在");
        return;
    }
    Json *j = req_json(r);
    if (!j || !jbool(j, "confirm", 0)) {
        json_free(j);
        res_error(res, 400, "confirm_required", "删除题库需要确认操作");
        return;
    }
    json_free(j);
    if (db_begin(r->db) != 0) {
        res_error(res, 500, "server_error", "删除失败");
        return;
    }
    if (!bank_delete_cascade(r->db, id)) {
        db_rollback(r->db);
        res_error(res, 500, "server_error", "删除失败");
        return;
    }
    audit_log(r, "bank_delete", "bank", id, "{\"cascade\":\"questions,derived,attempts,wrong,exams\"}");
    db_commit(r->db);
    res_ok_json(res, "{}");
}

/* ------------------------------------------------------------------ */
/* question handlers                                                   */
/* ------------------------------------------------------------------ */
static void h_questions_list(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    long long bank_id = param_id(r, 0);
    int admin = is_admin(r);
    if (!bank_is_owned(r->db, bank_id, r->user->id, admin)) {
        res_error(res, 404, "not_found", "题库不存在");
        return;
    }
    char *type = qget(r, "type");
    char *search = qget(r, "q");
    long long page, size;
    page_params(r, &page, &size);
    Sb sql;
    sb_init(&sql);
    sb_appendf(&sql, "%s WHERE q.bank_id=%lld", QUESTION_SELECT, bank_id);
    if (type && qtype_parse(type) != QT_INVALID) {
        sb_appendf(&sql, " AND q.type='%s'", qtype_parse(type) == QT_SINGLE ? "single" :
                                                        qtype_parse(type) == QT_MULTI ? "multi" :
                                                        qtype_parse(type) == QT_JUDGE ? "judge" :
                                                        qtype_parse(type) == QT_FILL ? "fill" : "short");
    }
    if (search && *search) {
        char *esc = db_escape(search);
        char *pat = xasprintf("'%%'||%s||'%%'", esc);
        sb_appendf(&sql, " AND (q.stem LIKE %s OR q.explanation LIKE %s)", pat, pat);
        free(pat);
        free(esc);
    }
    sb_appendf(&sql, " ORDER BY q.id DESC LIMIT %lld OFFSET %lld", size, (page - 1) * size);
    Prep *st = db_prep(r->db, sql.p);
    sb_free(&sql);

    Sb b;
    sb_init(&b);
    sb_append(&b, "{\"items\":[");
    int first = 1;
    while (st && db_step(st) == SQLITE_ROW) {
        if (!first)
            sb_putc(&b, ',');
        first = 0;
        append_question_json(&b, st, 0);
    }
    db_finalize(st);

    Sb csql;
    sb_init(&csql);
    sb_appendf(&csql, "SELECT COUNT(*) FROM questions WHERE bank_id=%lld", bank_id);
    if (search && *search) {
        char *esc = db_escape(search);
        char *pat = xasprintf("'%%'||%s||'%%'", esc);
        sb_appendf(&csql, " AND (stem LIKE %s OR explanation LIKE %s)", pat, pat);
        free(pat);
        free(esc);
    }
    Prep *c = db_prep(r->db, csql.p);
    sb_free(&csql);
    long long total = 0;
    if (c && db_step(c) == SQLITE_ROW)
        total = db_col_int(c, 0);
    db_finalize(c);
    sb_appendf(&b, "],\"total\":%lld,\"page\":%lld,\"page_size\":%lld}", total, page, size);
    res_ok_json(res, b.p);
    sb_free(&b);
    free(type);
    free(search);
}

static void h_question_create(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    long long bank_id = param_id(r, 0);
    int admin = is_admin(r);
    if (!bank_is_owned(r->db, bank_id, r->user->id, admin)) {
        res_error(res, 404, "not_found", "题库不存在");
        return;
    }
    Prep *bk = db_prep(r->db, "SELECT kind FROM banks WHERE id=?");
    db_bind_int(bk, 1, bank_id);
    int derived_bank = 0;
    if (bk && db_step(bk) == SQLITE_ROW)
        derived_bank = strcmp(db_col_text(bk, 0), "derived") == 0;
    db_finalize(bk);
    if (derived_bank) {
        res_error(res, 422, "derived_bank", "AI 衍生题库中的题目只能通过衍生功能生成");
        return;
    }
    Json *j = req_json(r);
    if (!j) {
        res_error(res, 400, "bad_request", "请求格式错误");
        return;
    }
    char *err = NULL;
    Json *q = validate_question(j, NULL, &err);
    json_free(j);
    if (!q) {
        res_error(res, 422, "invalid_question", err ? err : "题目数据无效");
        free(err);
        return;
    }
    char *options = json_dump(jobj_get(q, "options"));
    char *answer = json_dump(jobj_get(q, "answer"));
    char *kp = json_dump(jobj_get(q, "knowledge_points"));
    Prep *st = db_prep(r->db,
                       "INSERT INTO questions(bank_id,user_id,type,stem,options,answer,explanation,"
                       " knowledge_points,source_type,grading_criteria,case_sensitive,created_at,updated_at)"
                       " VALUES(?,?,?,?,?,?,?,?,'manual',?,?,?,?)");
    db_bind_int(st, 1, bank_id);
    db_bind_int(st, 2, r->user->id);
    db_bind_text(st, 3, jstr(q, "type", "single"));
    db_bind_text(st, 4, jstr(q, "stem", ""));
    db_bind_text(st, 5, options);
    db_bind_text(st, 6, answer);
    db_bind_text(st, 7, jstr(q, "explanation", ""));
    db_bind_text(st, 8, kp);
    db_bind_text(st, 9, jstr(q, "grading_criteria", ""));
    db_bind_int(st, 10, jbool(q, "case_sensitive", 0));
    db_bind_int(st, 11, now_s());
    db_bind_int(st, 12, now_s());
    int ok = db_done(st);
    db_finalize(st);
    free(options);
    free(answer);
    free(kp);
    json_free(q);
    if (!ok) {
        res_error(res, 500, "server_error", "保存题目失败");
        return;
    }
    long long qid = db_lastid(r->db);
    db_execf(r->db, "UPDATE banks SET updated_at=%lld WHERE id=%lld", now_s(), bank_id);
    audit_log(r, "question_create", "question", qid, "{}");
    char *out = question_json_by_id(r->db, qid);
    res_ok_json(res, out ? out : "{}");
    free(out);
}

static void h_question_get(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    long long qid = param_id(r, 0);
    if (!question_owned(r->db, qid, r->user->id, is_admin(r))) {
        res_error(res, 404, "not_found", "题目不存在");
        return;
    }
    char *out = question_json_by_id(r->db, qid);
    if (!out) {
        res_error(res, 404, "not_found", "题目不存在");
        return;
    }
    res_ok_json(res, out);
    free(out);
}

static void h_question_update(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    long long qid = param_id(r, 0);
    if (!question_owned(r->db, qid, r->user->id, is_admin(r))) {
        res_error(res, 404, "not_found", "题目不存在");
        return;
    }
    Prep *cur = db_prep(r->db, "SELECT bank_id,source_type FROM questions WHERE id=?");
    db_bind_int(cur, 1, qid);
    if (!cur || db_step(cur) != SQLITE_ROW) {
        db_finalize(cur);
        res_error(res, 404, "not_found", "题目不存在");
        return;
    }
    long long bank_id = db_col_int(cur, 0);
    const char *source = db_col_text(cur, 1);
    int derived = source && strcmp(source, "ai_derived") == 0;
    db_finalize(cur);
    if (derived) {
        res_error(res, 422, "derived_question", "衍生题不支持直接编辑");
        return;
    }
    Json *j = req_json(r);
    if (!j) {
        res_error(res, 400, "bad_request", "请求格式错误");
        return;
    }
    char *err = NULL;
    Json *q = validate_question(j, NULL, &err);
    json_free(j);
    if (!q) {
        res_error(res, 422, "invalid_question", err ? err : "题目数据无效");
        free(err);
        return;
    }
    char *options = json_dump(jobj_get(q, "options"));
    char *answer = json_dump(jobj_get(q, "answer"));
    char *kp = json_dump(jobj_get(q, "knowledge_points"));
    if (db_begin(r->db) != 0) {
        free(options);
        free(answer);
        free(kp);
        json_free(q);
        res_error(res, 500, "server_error", "保存失败");
        return;
    }
    Prep *st = db_prep(r->db,
                       "UPDATE questions SET type=?,stem=?,options=?,answer=?,explanation=?,"
                       " knowledge_points=?,grading_criteria=?,case_sensitive=?,updated_at=?"
                       " WHERE id=?");
    db_bind_text(st, 1, jstr(q, "type", "single"));
    db_bind_text(st, 2, jstr(q, "stem", ""));
    db_bind_text(st, 3, options);
    db_bind_text(st, 4, answer);
    db_bind_text(st, 5, jstr(q, "explanation", ""));
    db_bind_text(st, 6, kp);
    db_bind_text(st, 7, jstr(q, "grading_criteria", ""));
    db_bind_int(st, 8, jbool(q, "case_sensitive", 0));
    db_bind_int(st, 9, now_s());
    db_bind_int(st, 10, qid);
    int ok = db_done(st);
    db_finalize(st);
    free(options);
    free(answer);
    free(kp);
    json_free(q);
    if (!ok) {
        db_rollback(r->db);
        res_error(res, 500, "server_error", "保存失败");
        return;
    }
    question_reset_history(r->db, qid);
    db_execf(r->db, "UPDATE banks SET updated_at=%lld WHERE id=%lld", now_s(), bank_id);
    audit_log(r, "question_update", "question", qid, "{\"history_reset\":true}");
    db_commit(r->db);
    char *out = question_json_by_id(r->db, qid);
    res_ok_json(res, out ? out : "{}");
    free(out);
}

static void h_question_delete(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    long long qid = param_id(r, 0);
    if (!question_owned(r->db, qid, r->user->id, is_admin(r))) {
        res_error(res, 404, "not_found", "题目不存在");
        return;
    }
    Json *j = req_json(r);
    if (!j || !jbool(j, "confirm", 0)) {
        json_free(j);
        res_error(res, 400, "confirm_required", "删除题目需要确认操作");
        return;
    }
    json_free(j);
    if (db_begin(r->db) != 0) {
        res_error(res, 500, "server_error", "删除失败");
        return;
    }
    if (!question_delete_cascade(r->db, qid)) {
        db_rollback(r->db);
        res_error(res, 500, "server_error", "删除失败");
        return;
    }
    audit_log(r, "question_delete", "question", qid, "{\"cascade\":\"derived,attempts,wrong\"}");
    db_commit(r->db);
    res_ok_json(res, "{}");
}

void banks_register_routes(Router *rt)
{
    router_add(rt, "GET", "/api/banks", h_banks_list);
    router_add(rt, "POST", "/api/banks", h_bank_create);
    router_add(rt, "GET", "/api/banks/:id", h_bank_get);
    router_add(rt, "PATCH", "/api/banks/:id", h_bank_update);
    router_add(rt, "DELETE", "/api/banks/:id", h_bank_delete);
    router_add(rt, "GET", "/api/banks/:id/questions", h_questions_list);
    router_add(rt, "POST", "/api/banks/:id/questions", h_question_create);
    router_add(rt, "GET", "/api/questions/:id", h_question_get);
    router_add(rt, "PATCH", "/api/questions/:id", h_question_update);
    router_add(rt, "DELETE", "/api/questions/:id", h_question_delete);
}
