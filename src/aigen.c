#include "qb.h"

#include <ctype.h>
#include <fcntl.h>
#include <pthread.h>
#include <sys/stat.h>
#include <unistd.h>

#define AI_MAX_INPUT (1024 * 1024)
#define AI_MAX_ITEMS 500
#define AI_MAX_PER_CALL 20
#define AI_CHUNK_CHARS 5000

static pthread_t g_workers[8];
static int g_worker_count;
static volatile int g_stop;
static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t g_cv = PTHREAD_COND_INITIALIZER;

/* ------------------------------------------------------------------ */
/* helpers                                                             */
/* ------------------------------------------------------------------ */
static void task_json_item(const Json *item, Sb *b)
{
    sb_append(b, "{\"type\":");
    sb_json_str(b, jstr(item, "type", "single"));
    sb_append(b, ",\"stem\":");
    sb_json_str(b, jstr(item, "stem", ""));
    sb_append(b, ",\"options\":");
    char *o = json_dump(jobj_get(item, "options"));
    sb_append(b, o && *o ? o : "[]");
    free(o);
    sb_append(b, ",\"answer\":");
    char *a = json_dump(jobj_get(item, "answer"));
    sb_append(b, a && *a ? a : "{}");
    free(a);
    sb_append(b, ",\"explanation\":");
    sb_json_str(b, jstr(item, "explanation", ""));
    sb_append(b, ",\"knowledge_points\":");
    char *k = json_dump(jobj_get(item, "knowledge_points"));
    sb_append(b, k && *k ? k : "[]");
    free(k);
    sb_append(b, ",\"grading_criteria\":");
    sb_json_str(b, jstr(item, "grading_criteria", ""));
    sb_append(b, ",\"case_sensitive\":");
    sb_append(b, jbool(item, "case_sensitive", 0) ? "true" : "false");
    sb_appendf(b, ",\"origin_question_id\":%lld", jint(item, "origin_question_id", 0));
    sb_append(b, "}");
}

static long long derived_bank_for(Db *db, long long user_id)
{
    Prep *st = db_prep(db, "SELECT id FROM banks WHERE user_id=? AND kind='derived' ORDER BY id LIMIT 1");
    db_bind_int(st, 1, user_id);
    long long id = 0;
    if (st && db_step(st) == SQLITE_ROW)
        id = db_col_int(st, 0);
    db_finalize(st);
    if (id)
        return id;
    Prep *ins = db_prep(db,
                        "INSERT INTO banks(user_id,name,description,kind,created_at,updated_at)"
                        " VALUES(?,?,'由 AI 根据错题生成的衍生题目','derived',?,?)");
    db_bind_int(ins, 1, user_id);
    db_bind_text(ins, 2, "AI 衍生题库");
    db_bind_int(ins, 3, now_s());
    db_bind_int(ins, 4, now_s());
    if (db_done(ins))
        id = db_lastid(db);
    db_finalize(ins);
    return id;
}

static int insert_question_row(Db *db, long long user_id, long long bank_id, Json *q,
                               const char *source_type, long long origin_id, long long *out_id)
{
    char *options = json_dump(jobj_get(q, "options"));
    char *answer = json_dump(jobj_get(q, "answer"));
    char *kp = json_dump(jobj_get(q, "knowledge_points"));
    Prep *st = db_prep(db,
                       "INSERT INTO questions(bank_id,user_id,type,stem,options,answer,explanation,"
                       " knowledge_points,source_type,origin_question_id,grading_criteria,"
                       " case_sensitive,created_at,updated_at)"
                       " VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)");
    db_bind_int(st, 1, bank_id);
    db_bind_int(st, 2, user_id);
    db_bind_text(st, 3, jstr(q, "type", "single"));
    db_bind_text(st, 4, jstr(q, "stem", ""));
    db_bind_text(st, 5, options);
    db_bind_text(st, 6, answer);
    db_bind_text(st, 7, jstr(q, "explanation", ""));
    db_bind_text(st, 8, kp);
    db_bind_text(st, 9, source_type);
    if (origin_id)
        db_bind_int(st, 10, origin_id);
    else
        db_bind_null(st, 10);
    db_bind_text(st, 11, jstr(q, "grading_criteria", ""));
    db_bind_int(st, 12, jbool(q, "case_sensitive", 0));
    db_bind_int(st, 13, now_s());
    db_bind_int(st, 14, now_s());
    int ok = db_done(st);
    db_finalize(st);
    free(options);
    free(answer);
    free(kp);
    if (!ok)
        return -1;
    if (out_id)
        *out_id = db_lastid(db);
    return 0;
}

static void update_progress(Db *db, long long task_id, long long progress, long long total)
{
    Prep *st = db_prep(db, "UPDATE ai_tasks SET progress=?, total=?, updated_at=? WHERE id=?");
    db_bind_int(st, 1, progress);
    db_bind_int(st, 2, total);
    db_bind_int(st, 3, now_s());
    db_bind_int(st, 4, task_id);
    db_done(st);
    db_finalize(st);
}

static int task_cancel_requested(Db *db, long long task_id)
{
    Prep *st = db_prep(db, "SELECT cancel_requested FROM ai_tasks WHERE id=?");
    db_bind_int(st, 1, task_id);
    int v = 0;
    if (st && db_step(st) == SQLITE_ROW)
        v = (int)db_col_int(st, 0);
    db_finalize(st);
    return v;
}

static void finish_task(Db *db, long long task_id, const char *status, Json *result,
                        const char *error)
{
    char *res = result ? json_dump(result) : NULL;
    /* drop the uploaded text content from stored params */
    Prep *p = db_prep(db, "SELECT params FROM ai_tasks WHERE id=?");
    db_bind_int(p, 1, task_id);
    char *params_copy = NULL;
    if (p && db_step(p) == SQLITE_ROW && db_col_text(p, 0))
        params_copy = xstrdup(db_col_text(p, 0));
    db_finalize(p);
    char *new_params = params_copy;
    if (params_copy) {
        Json *pj = json_parse(params_copy, strlen(params_copy), NULL);
        if (pj) {
            Json *content = jobj_get(pj, "content");
            if (content) {
                json_obj_set_str(pj, "content", "");
                new_params = json_dump(pj);
            }
            json_free(pj);
        }
    }
    Prep *st = db_prep(db,
                       "UPDATE ai_tasks SET status=?, result=?, error=?, params=?, updated_at=?,"
                       " finished_at=? WHERE id=?");
    db_bind_text(st, 1, status);
    db_bind_text(st, 2, res);
    db_bind_text(st, 3, error);
    db_bind_text(st, 4, new_params);
    db_bind_int(st, 5, now_s());
    db_bind_int(st, 6, now_s());
    db_bind_int(st, 7, task_id);
    db_done(st);
    db_finalize(st);
    free(params_copy);
    if (new_params != params_copy)
        free(new_params);
    free(res);
}

/* ------------------------------------------------------------------ */
/* prompt + generation                                                 */
/* ------------------------------------------------------------------ */
static const char *TYPE_HINT =
    "题型取值: single(单选), multi(多选), judge(判断), fill(填空), short(简答)。\n"
    "答案字段格式:\n"
    " single: {\"choice\":\"A\"}\n"
    " multi: {\"choices\":[\"A\",\"C\"]}\n"
    " judge: {\"value\":true}\n"
    " fill: {\"blanks\":[[\"答案\",\"同义词\"],[\"第二个空\"]]}\n"
    " short: {\"reference\":\"参考答案\"}\n"
    "单选题/多选题必须提供 options 数组（字符串数组，2-10 个）。\n";

static Json *build_type_array(const char *types_csv)
{
    Json *arr = json_arr_new();
    if (!types_csv || !*types_csv) {
        const char *all[] = {"single", "multi", "judge", "fill", "short"};
        for (int i = 0; i < 5; i++)
            json_arr_push(arr, json_new_str(all[i]));
        return arr;
    }
    char *tmp = xstrdup(types_csv);
    char *save = NULL;
    for (char *tok = strtok_r(tmp, ",", &save); tok; tok = strtok_r(NULL, ",", &save)) {
        tok = str_trim(tok);
        QType t = qtype_parse(tok);
        if (t != QT_INVALID)
            json_arr_push(arr, json_new_str(qtype_name(t)));
    }
    free(tmp);
    if (jlen(arr) == 0) {
        const char *all[] = {"single", "multi", "judge", "fill", "short"};
        for (int i = 0; i < 5; i++)
            json_arr_push(arr, json_new_str(all[i]));
    }
    return arr;
}

static const char *types_join(const Json *types, char *buf, size_t cap)
{
    buf[0] = '\0';
    for (size_t i = 0; i < jlen(types); i++) {
        Json *v = jidx(types, i);
        if (v && v->t == J_STR) {
            if (buf[0])
                strncat(buf, ",", cap - strlen(buf) - 1);
            strncat(buf, v->s, cap - strlen(buf) - 1);
        }
    }
    if (!buf[0])
        snprintf(buf, cap, "single,multi,judge,fill,short");
    return buf;
}

static int ai_generate_items(Db *db, long long user_id, const char *kind, const char *prompt,
                             Json *out_items, int limit)
{
    char *text = NULL, *err = NULL;
    int rc = ai_chat(db, user_id, kind,
                     "你是严谨的出题助手。严格按照要求只输出 JSON，不要输出解释或 Markdown 代码块。",
                     prompt, &text, &err);
    if (rc != 0) {
        free(err);
        return -1;
    }
    Json *parsed = ai_extract_json(text);
    free(text);
    if (!parsed) {
        free(err);
        return -1;
    }
    Json *items = parsed;
    if (parsed->t == J_OBJ) {
        items = jarr(parsed, "questions");
        if (!items)
            items = jarr(parsed, "items");
    }
    int added = 0;
    if (items && items->t == J_ARR) {
        for (size_t i = 0; i < jlen(items) && added < limit; i++) {
            Json *it = jidx(items, i);
            if (!it || it->t != J_OBJ)
                continue;
            char *verr = NULL;
            Json *canon = validate_question(it, NULL, &verr);
            free(verr);
            if (!canon)
                continue;
            json_arr_push(out_items, canon);
            added++;
        }
    }
    if (items != parsed)
        json_free(parsed);
    else
        json_free(parsed);
    free(err);
    return added;
}

/* Split content into roughly equal chunks on newline boundaries. */
static int chunk_content(const char *content, char ***out, size_t **lens)
{
    size_t len = strlen(content);
    int chunks = (int)((len + AI_CHUNK_CHARS - 1) / AI_CHUNK_CHARS);
    if (chunks < 1)
        chunks = 1;
    if (chunks > 40)
        chunks = 40;
    char **arr = xcalloc((size_t)chunks, sizeof(char *));
    size_t *lens_arr = xcalloc((size_t)chunks, sizeof(size_t));
    size_t per = (len + (size_t)chunks - 1) / (size_t)chunks;
    size_t pos = 0;
    for (int i = 0; i < chunks; i++) {
        size_t take = per;
        if (pos + take > len)
            take = len - pos;
        if (i == chunks - 1)
            take = len - pos;
        if (pos + take < len) {
            size_t j = pos + take;
            while (j > pos && content[j] != '\n')
                j--;
            if (j > pos)
                take = j - pos;
        }
        arr[i] = xstrndup(content + pos, take);
        lens_arr[i] = take;
        pos += take;
        if (pos >= len)
            break;
    }
    *out = arr;
    *lens = lens_arr;
    return chunks;
}

static int run_text_task(Db *db, long long task_id, long long user_id, Json *params)
{
    const char *content = jstr(params, "content", "");
    int count = (int)jint(params, "count", 10);
    Json *types = jarr(params, "types");
    if (count < 1)
        count = 1;
    if (count > AI_MAX_ITEMS)
        count = AI_MAX_ITEMS;
    if (!content || !*content) {
        finish_task(db, task_id, "failed", NULL, "上传内容为空");
        return -1;
    }
    char **chunks = NULL;
    size_t *lens = NULL;
    int nchunks = chunk_content(content, &chunks, &lens);
    Json *items = json_arr_new();
    update_progress(db, task_id, 0, count);
    int remaining = count;
    int round = 0;
    int empty_rounds = 0;
    while (remaining > 0 && round < 200) {
        int ci = round % nchunks;
        round++;
        if (task_cancel_requested(db, task_id)) {
            for (int k = 0; k < nchunks; k++)
                free(chunks[k]);
            free(chunks);
            free(lens);
            json_free(items);
            finish_task(db, task_id, "cancelled", NULL, NULL);
            return -1;
        }
        int want = remaining > AI_MAX_PER_CALL ? AI_MAX_PER_CALL : remaining;
        Sb prompt;
        sb_init(&prompt);
        char tb[128];
        if (round > nchunks)
            sb_append(&prompt, "请继续生成新的题目，避免与之前的题目重复。\n");
        sb_appendf(&prompt,
                   "请根据以下资料生成 %d 道题目。允许的题型: %s，可混合使用。\n"
                   "输出 JSON 数组，每个元素包含字段: type, stem, options, answer, explanation, knowledge_points。\n"
                   "%s\n"
                   "资料:\n%s\n",
                   want, types_join(types, tb, sizeof(tb)), TYPE_HINT, chunks[ci]);
        int added = ai_generate_items(db, user_id, "text_task", prompt.p, items, want);
        sb_free(&prompt);
        if (added < 0) {
            if (round == 1 && nchunks == 1) {
                for (int k = 0; k < nchunks; k++)
                    free(chunks[k]);
                free(chunks);
                free(lens);
                json_free(items);
                finish_task(db, task_id, "failed", NULL, "AI 生成失败，请稍后重试");
                return -1;
            }
            if (++empty_rounds >= 2)
                break;
            continue;
        }
        /* respect requested types */
        size_t before = jlen(items) - (size_t)added;
        for (size_t k = jlen(items); k > before; k--) {
            Json *it = jidx(items, k - 1);
            int ok = 0;
            for (size_t t = 0; t < jlen(types); t++) {
                Json *tv = jidx(types, t);
                if (tv && tv->t == J_STR && strcmp(tv->s, jstr(it, "type", "")) == 0) {
                    ok = 1;
                    break;
                }
            }
            if (!ok)
                json_arr_remove(items, k - 1);
        }
        int gained = (int)(jlen(items) - before);
        remaining = count - (int)jlen(items);
        update_progress(db, task_id, (long long)jlen(items), count);
        if (gained <= 0) {
            if (++empty_rounds >= 2)
                break;
        } else {
            empty_rounds = 0;
        }
    }
    for (int k = 0; k < nchunks; k++)
        free(chunks[k]);
    free(chunks);
    free(lens);

    if (jlen(items) == 0) {
        json_free(items);
        finish_task(db, task_id, "failed", NULL, "AI 未生成有效题目");
        return -1;
    }
    long long produced = (long long)jlen(items);
    Json *result = json_obj_new();
    json_obj_set(result, "items", items);
    finish_task(db, task_id, "success", result, NULL);
    json_free(result);
    update_progress(db, task_id, produced, count);
    return 0;
}

static int run_derive_task(Db *db, long long task_id, long long user_id, Json *params)
{
    Json *origins = jarr(params, "origin_ids");
    Json *types = jarr(params, "types");
    if (!origins || jlen(origins) == 0) {
        finish_task(db, task_id, "failed", NULL, "未选择原始错题");
        return -1;
    }
    long long total = (long long)jlen(origins);
    Json *items = json_arr_new();
    for (size_t i = 0; i < jlen(origins); i++) {
        if (task_cancel_requested(db, task_id)) {
            json_free(items);
            finish_task(db, task_id, "cancelled", NULL, NULL);
            return -1;
        }
        Json *ov = jidx(origins, i);
        long long origin_id = 0;
        if (ov && ov->t == J_NUM)
            origin_id = (long long)ov->num;
        if (!origin_id)
            continue;
        char *qjson = question_json_by_id(db, origin_id);
        if (!qjson) {
            update_progress(db, task_id, (long long)i + 1, total);
            continue;
        }
        /* verify ownership */
        int owned = question_owned(db, origin_id, user_id, 0);
        if (!owned) {
            free(qjson);
            continue;
        }
        Sb prompt;
        sb_init(&prompt);
        char tb[128];
        sb_appendf(&prompt,
                   "请针对下面这道原始题目，生成 1 道考查相似知识点的衍生题目。\n"
                   "允许的题型: %s。\n"
                   "输出 JSON 数组（只含 1 个元素），字段: type, stem, options, answer, explanation, knowledge_points。\n"
                   "%s\n"
                   "原始题目:\n%s\n",
                   types_join(types, tb, sizeof(tb)), TYPE_HINT, qjson);
        Json *tmp = json_arr_new();
        int added = ai_generate_items(db, user_id, "derive_task", prompt.p, tmp, 1);
        sb_free(&prompt);
        free(qjson);
        if (added > 0 && jlen(tmp) > 0) {
            Json *first = json_clone(jidx(tmp, 0));
            json_obj_set_int(first, "origin_question_id", origin_id);
            json_arr_push(items, first);
            json_arr_remove(tmp, 0);
        }
        json_free(tmp);
        update_progress(db, task_id, (long long)i + 1, total);
    }
    if (jlen(items) == 0) {
        json_free(items);
        finish_task(db, task_id, "failed", NULL, "AI 未能生成衍生题，请稍后重试");
        return -1;
    }
    Json *result = json_obj_new();
    json_obj_set(result, "items", items);
    finish_task(db, task_id, "success", result, NULL);
    json_free(result);
    return 0;
}

/* ------------------------------------------------------------------ */
/* worker threads                                                      */
/* ------------------------------------------------------------------ */
static void *worker_main(void *arg)
{
    (void)arg;
    for (;;) {
        pthread_mutex_lock(&g_mu);
        if (g_stop) {
            pthread_mutex_unlock(&g_mu);
            break;
        }
        struct timespec ts;
        clock_gettime(CLOCK_REALTIME, &ts);
        ts.tv_sec += 1;
        pthread_cond_timedwait(&g_cv, &g_mu, &ts);
        pthread_mutex_unlock(&g_mu);
        if (g_stop)
            break;

        Db *db = db_acquire();
        long long task_id = 0;
        Prep *st = db_prep(db, "SELECT id FROM ai_tasks WHERE status='pending' ORDER BY id LIMIT 1");
        if (st && db_step(st) == SQLITE_ROW)
            task_id = db_col_int(st, 0);
        db_finalize(st);
        if (!task_id) {
            db_release(db);
            continue;
        }
        Prep *up = db_prep(db, "UPDATE ai_tasks SET status='running', updated_at=? WHERE id=? AND status='pending'");
        db_bind_int(up, 1, now_s());
        db_bind_int(up, 2, task_id);
        db_done(up);
        int claimed = db_changes(db) == 1;
        db_finalize(up);
        if (!claimed) {
            db_release(db);
            continue;
        }
        long long user_id = 0;
        char *kind = NULL;
        char *params_s = NULL;
        Prep *g = db_prep(db, "SELECT user_id,kind,params FROM ai_tasks WHERE id=?");
        db_bind_int(g, 1, task_id);
        if (g && db_step(g) == SQLITE_ROW) {
            user_id = db_col_int(g, 0);
            kind = xstrdup(db_col_text(g, 1) ? db_col_text(g, 1) : "");
            params_s = xstrdup(db_col_text(g, 2) ? db_col_text(g, 2) : "{}");
        }
        db_finalize(g);
        Json *params = params_s ? json_parse(params_s, strlen(params_s), NULL) : NULL;
        free(params_s);
        if (params) {
            log_info("ai task %lld started (kind=%s user=%lld)", task_id, kind ? kind : "?", user_id);
            if (kind && strcmp(kind, "text") == 0)
                run_text_task(db, task_id, user_id, params);
            else if (kind && strcmp(kind, "derive") == 0)
                run_derive_task(db, task_id, user_id, params);
            else
                finish_task(db, task_id, "failed", NULL, "未知任务类型");
            json_free(params);
        } else {
            finish_task(db, task_id, "failed", NULL, "任务参数损坏");
        }
        free(kind);
        db_release(db);
        pthread_mutex_lock(&g_mu);
        pthread_cond_broadcast(&g_cv);
        pthread_mutex_unlock(&g_mu);
    }
    return NULL;
}

void tasks_init(void)
{
    int n = g_cfg.workers > 0 ? g_cfg.workers : 2;
    if (n > 8)
        n = 8;
    g_worker_count = 0;
    for (int i = 0; i < n; i++) {
        if (pthread_create(&g_workers[g_worker_count], NULL, worker_main, NULL) == 0)
            g_worker_count++;
    }
    log_info("ai task workers started: %d", g_worker_count);
}

void tasks_shutdown(void)
{
    pthread_mutex_lock(&g_mu);
    g_stop = 1;
    pthread_cond_broadcast(&g_cv);
    pthread_mutex_unlock(&g_mu);
    for (int i = 0; i < g_worker_count; i++)
        pthread_join(g_workers[i], NULL);
    g_worker_count = 0;
}

void tasks_wake(void)
{
    pthread_mutex_lock(&g_mu);
    pthread_cond_broadcast(&g_cv);
    pthread_mutex_unlock(&g_mu);
}

int tasks_worker_count(void)
{
    return g_worker_count;
}

/* ------------------------------------------------------------------ */
/* HTTP handlers                                                       */
/* ------------------------------------------------------------------ */
static int valid_filename(const char *name)
{
    if (!name || !*name || strlen(name) > 200)
        return 0;
    if (strchr(name, '/') || strchr(name, '\\') || strstr(name, ".."))
        return 0;
    const char *dot = strrchr(name, '.');
    if (!dot)
        return 0;
    return str_ieq(dot, ".txt") || str_ieq(dot, ".md");
}

static int text_is_plain(const char *s, size_t len)
{
    for (size_t i = 0; i < len; i++) {
        unsigned char c = (unsigned char)s[i];
        if (c == 0)
            return 0;
        if (c < 0x20 && c != '\n' && c != '\r' && c != '\t')
            return 0;
    }
    return 1;
}

static void h_task_create_text(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    if (!rate_allow("ai_generate", r->ip, 20, 60)) {
        res_error(res, 429, "rate_limited", "生成请求过于频繁，请稍后再试");
        return;
    }
    Json *j = req_json(r);
    if (!j) {
        res_error(res, 400, "bad_request", "请求格式错误");
        return;
    }
    const char *filename_j = jstr(j, "filename", "资料.txt");
    const char *content_j = jstr(j, "content", "");
    char *filename = xstrdup(filename_j);
    char *content = xstrdup(content_j);
    int count = (int)jint(j, "count", 10);
    int keep_file = jbool(j, "keep_file", 0);
    long long bank_id = jint(j, "bank_id", 0);
    const char *bank_name = jstr(j, "bank_name", NULL);
    Json *types = jarr(j, "types");
    size_t clen = strlen(content);

    if (!valid_filename(filename)) {
        free(filename);
        free(content);
        json_free(j);
        res_error(res, 422, "invalid_file", "仅支持 .txt 或 .md 文件");
        return;
    }
    if (clen == 0 || clen > AI_MAX_INPUT) {
        free(filename);
        free(content);
        json_free(j);
        res_error(res, 413, "invalid_size", "文件内容需为非空且不超过 1 MB");
        return;
    }
    if (!text_is_plain(content, clen)) {
        free(filename);
        free(content);
        json_free(j);
        res_error(res, 415, "invalid_content", "文件内容不是有效文本");
        return;
    }
    if (count < 1 || count > AI_MAX_ITEMS) {
        free(filename);
        free(content);
        json_free(j);
        res_error(res, 422, "invalid_count", "题目数量需为 1-500");
        return;
    }
    if (bank_id && !bank_is_owned(r->db, bank_id, r->user->id, 0)) {
        free(filename);
        free(content);
        json_free(j);
        res_error(res, 404, "not_found", "目标题库不存在");
        return;
    }
    if (bank_name && strlen(bank_name) > 100) {
        free(filename);
        free(content);
        json_free(j);
        res_error(res, 422, "invalid_bank", "题库名称过长");
        return;
    }
    char *types_csv = NULL;
    if (types && types->t == J_ARR) {
        Sb tb;
        sb_init(&tb);
        for (size_t i = 0; i < jlen(types); i++) {
            Json *v = jidx(types, i);
            if (v && v->t == J_STR && qtype_parse(v->s) != QT_INVALID) {
                if (tb.len)
                    sb_putc(&tb, ',');
                sb_append(&tb, qtype_name(qtype_parse(v->s)));
            }
        }
        types_csv = tb.p ? tb.p : xstrdup("");
    }
    Json *params = json_obj_new();
    json_obj_set_str(params, "filename", filename);
    json_obj_set_str(params, "content", content);
    json_obj_set_int(params, "count", count);
    json_obj_set_int(params, "bank_id", bank_id);
    if (bank_name && *bank_name)
        json_obj_set_str(params, "bank_name", bank_name);
    json_obj_set_bool(params, "keep_file", keep_file);
    json_obj_set(params, "types", build_type_array(types_csv));
    free(types_csv);
    char *params_s = json_dump(params);
    json_free(params);

    Prep *st = db_prep(r->db,
                       "INSERT INTO ai_tasks(user_id,kind,status,params,progress,total,created_at,updated_at)"
                       " VALUES(?,'text','pending',?,0,?,?,?)");
    db_bind_int(st, 1, r->user->id);
    db_bind_text(st, 2, params_s);
    db_bind_int(st, 3, count);
    db_bind_int(st, 4, now_s());
    db_bind_int(st, 5, now_s());
    int ok = db_done(st);
    db_finalize(st);
    free(params_s);
    json_free(j);
    if (!ok) {
        free(filename);
        free(content);
        res_error(res, 500, "server_error", "创建生成任务失败");
        return;
    }
    long long task_id = db_lastid(r->db);
    if (keep_file) {
        char *dir = xasprintf("%s/%lld", g_cfg.upload_dir, r->user->id);
        mkdir_p(dir, 0700);
        char *token = rand_token(8);
        char *path = xasprintf("%s/%s-%s", dir, token, filename);
        free(token);
        if (file_write_atomic(path, content, clen) == 0) {
            Prep *u = db_prep(r->db,
                              "INSERT INTO uploads(user_id,task_id,filename,stored_path,size,keep_file,created_at)"
                              " VALUES(?,?,?,?,?,1,?)");
            db_bind_int(u, 1, r->user->id);
            db_bind_int(u, 2, task_id);
            db_bind_text(u, 3, filename);
            db_bind_text(u, 4, path);
            db_bind_int(u, 5, (long long)clen);
            db_bind_int(u, 6, now_s());
            db_done(u);
            db_finalize(u);
        }
        free(path);
        free(dir);
    }
    audit_log(r, "ai_task_create", "ai_task", task_id, "{\"kind\":\"text\"}");
    tasks_wake();
    Sb b;
    sb_init(&b);
    sb_appendf(&b, "{\"task_id\":%lld,\"status\":\"pending\",\"total\":%d}", task_id, count);
    res_ok_json(res, b.p);
    sb_free(&b);
    free(filename);
    free(content);
}

static void h_task_create_derive(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    if (!rate_allow("ai_derive", r->ip, 20, 60)) {
        res_error(res, 429, "rate_limited", "生成请求过于频繁，请稍后再试");
        return;
    }
    long long derived_enabled = 0;
    Prep *s = db_prep(r->db, "SELECT derived_enabled FROM user_settings WHERE user_id=?");
    db_bind_int(s, 1, r->user->id);
    if (s && db_step(s) == SQLITE_ROW)
        derived_enabled = db_col_int(s, 0);
    db_finalize(s);
    if (!derived_enabled) {
        res_error(res, 422, "derived_disabled", "请先在个人设置中开启 AI 衍生题功能");
        return;
    }
    Json *j = req_json(r);
    if (!j) {
        res_error(res, 400, "bad_request", "请求格式错误");
        return;
    }
    Json *ids = jarr(j, "question_ids");
    if (!ids || jlen(ids) == 0 || jlen(ids) > 20) {
        json_free(j);
        res_error(res, 422, "invalid_selection", "请选择 1-20 道错题");
        return;
    }
    Json *origin_ids = json_arr_new();
    for (size_t i = 0; i < jlen(ids); i++) {
        Json *v = jidx(ids, i);
        long long qid = 0;
        if (v && v->t == J_NUM)
            qid = (long long)v->num;
        if (!qid || !question_owned(r->db, qid, r->user->id, 0))
            continue;
        Prep *q = db_prep(r->db, "SELECT source_type,COALESCE(origin_question_id,0) FROM questions WHERE id=?");
        db_bind_int(q, 1, qid);
        int derived_q = 0;
        if (q && db_step(q) == SQLITE_ROW) {
            const char *stype = db_col_text(q, 0);
            derived_q = stype && strcmp(stype, "ai_derived") == 0;
        }
        db_finalize(q);
        if (derived_q)
            continue; /* 衍生题不可继续衍生 */
        Json *num = xcalloc(1, sizeof(*num));
        num->t = J_NUM;
        num->num = (double)qid;
        json_arr_push(origin_ids, num);
    }
    if (jlen(origin_ids) == 0) {
        json_free(origin_ids);
        json_free(j);
        res_error(res, 422, "invalid_selection", "所选题目不可用于衍生（衍生题不能二次衍生）");
        return;
    }
    char *types_csv = NULL;
    Json *types = jarr(j, "types");
    if (types && types->t == J_ARR) {
        Sb tb;
        sb_init(&tb);
        for (size_t i = 0; i < jlen(types); i++) {
            Json *v = jidx(types, i);
            if (v && v->t == J_STR && qtype_parse(v->s) != QT_INVALID) {
                if (tb.len)
                    sb_putc(&tb, ',');
                sb_append(&tb, qtype_name(qtype_parse(v->s)));
            }
        }
        types_csv = tb.p ? tb.p : xstrdup("");
    }
    Json *params = json_obj_new();
    json_obj_set(params, "origin_ids", origin_ids);
    json_obj_set(params, "types", build_type_array(types_csv));
    free(types_csv);
    char *params_s = json_dump(params);
    json_free(params);
    Prep *st = db_prep(r->db,
                       "INSERT INTO ai_tasks(user_id,kind,status,params,progress,total,created_at,updated_at)"
                       " VALUES(?,'derive','pending',?,0,?,?,?)");
    db_bind_int(st, 1, r->user->id);
    db_bind_text(st, 2, params_s);
    db_bind_int(st, 3, (long long)jlen(ids));
    db_bind_int(st, 4, now_s());
    db_bind_int(st, 5, now_s());
    int ok = db_done(st);
    db_finalize(st);
    free(params_s);
    json_free(j);
    if (!ok) {
        res_error(res, 500, "server_error", "创建衍生任务失败");
        return;
    }
    long long task_id = db_lastid(r->db);
    audit_log(r, "ai_task_create", "ai_task", task_id, "{\"kind\":\"derive\"}");
    tasks_wake();
    Sb b;
    sb_init(&b);
    sb_appendf(&b, "{\"task_id\":%lld,\"status\":\"pending\"}", task_id);
    res_ok_json(res, b.p);
    sb_free(&b);
}

static void h_task_get(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    long long id = 0;
    str_to_ll(r->params[0], &id);
    Prep *st = db_prep(r->db,
                       "SELECT user_id,kind,status,progress,total,result,error,created_at,finished_at,confirmed,params"
                       " FROM ai_tasks WHERE id=?");
    db_bind_int(st, 1, id);
    if (!st || db_step(st) != SQLITE_ROW) {
        db_finalize(st);
        res_error(res, 404, "not_found", "任务不存在");
        return;
    }
    long long owner = db_col_int(st, 0);
    if (owner != r->user->id) {
        db_finalize(st);
        res_error(res, 404, "not_found", "任务不存在");
        return;
    }
    Sb b;
    sb_init(&b);
    sb_appendf(&b, "{\"id\":%lld,\"kind\":", id);
    sb_json_str(&b, db_col_text(st, 1));
    sb_append(&b, ",\"status\":");
    sb_json_str(&b, db_col_text(st, 2));
    sb_appendf(&b, ",\"progress\":%lld,\"total\":%lld", db_col_int(st, 3), db_col_int(st, 4));
    sb_append(&b, ",\"error\":");
    if (db_col_is_null(st, 6))
        sb_append(&b, "null");
    else
        sb_json_str(&b, db_col_text(st, 6));
    sb_appendf(&b, ",\"created_at\":%lld", db_col_int(st, 7));
    sb_append(&b, ",\"finished_at\":");
    if (db_col_is_null(st, 8))
        sb_append(&b, "null");
    else
        sb_appendf(&b, "%lld", db_col_int(st, 8));
    sb_appendf(&b, ",\"confirmed\":%s", db_col_int(st, 9) ? "true" : "false");
    if (!db_col_is_null(st, 10)) {
        Json *params = json_parse(db_col_text(st, 10), strlen(db_col_text(st, 10)), NULL);
        if (params) {
            sb_append(&b, ",\"bank_id\":");
            sb_appendf(&b, "%lld", jint(params, "bank_id", 0));
            sb_append(&b, ",\"bank_name\":");
            sb_json_str(&b, jstr(params, "bank_name", ""));
            json_free(params);
        }
    }
    sb_append(&b, ",\"items\":");
    if (!db_col_is_null(st, 5)) {
        Json *result = json_parse(db_col_text(st, 5), strlen(db_col_text(st, 5)), NULL);
        Json *items = result ? jarr(result, "items") : NULL;
        if (items) {
            sb_append(&b, "[");
            for (size_t i = 0; i < jlen(items); i++) {
                if (i)
                    sb_putc(&b, ',');
                task_json_item(jidx(items, i), &b);
            }
            sb_append(&b, "]");
        } else {
            sb_append(&b, "[]");
        }
        json_free(result);
    } else {
        sb_append(&b, "[]");
    }
    sb_append(&b, "}");
    db_finalize(st);
    res_ok_json(res, b.p);
    sb_free(&b);
}

static void h_task_list(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    Prep *st = db_prep(r->db,
                       "SELECT id,kind,status,progress,total,error,created_at,confirmed"
                       " FROM ai_tasks WHERE user_id=? ORDER BY id DESC LIMIT 20");
    db_bind_int(st, 1, r->user->id);
    Sb b;
    sb_init(&b);
    sb_append(&b, "{\"items\":[");
    int first = 1;
    while (st && db_step(st) == SQLITE_ROW) {
        if (!first)
            sb_putc(&b, ',');
        first = 0;
        sb_appendf(&b, "{\"id\":%lld,\"kind\":", db_col_int(st, 0));
        sb_json_str(&b, db_col_text(st, 1));
        sb_append(&b, ",\"status\":");
        sb_json_str(&b, db_col_text(st, 2));
        sb_appendf(&b, ",\"progress\":%lld,\"total\":%lld,\"error\":",
                   db_col_int(st, 3), db_col_int(st, 4));
        if (db_col_is_null(st, 5))
            sb_append(&b, "null");
        else
            sb_json_str(&b, db_col_text(st, 5));
        sb_appendf(&b, ",\"created_at\":%lld,\"confirmed\":%s}",
                   db_col_int(st, 6), db_col_int(st, 7) ? "true" : "false");
    }
    db_finalize(st);
    sb_append(&b, "]}");
    res_ok_json(res, b.p);
    sb_free(&b);
}

static void h_task_cancel(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    long long id = 0;
    str_to_ll(r->params[0], &id);
    Prep *st = db_prep(r->db, "SELECT user_id,status FROM ai_tasks WHERE id=?");
    db_bind_int(st, 1, id);
    if (!st || db_step(st) != SQLITE_ROW) {
        db_finalize(st);
        res_error(res, 404, "not_found", "任务不存在");
        return;
    }
    long long owner = db_col_int(st, 0);
    const char *status = db_col_text(st, 1);
    char *status_copy = xstrdup(status ? status : "");
    db_finalize(st);
    if (owner != r->user->id) {
        free(status_copy);
        res_error(res, 404, "not_found", "任务不存在");
        return;
    }
    if (strcmp(status_copy, "success") == 0 || strcmp(status_copy, "failed") == 0 ||
        strcmp(status_copy, "cancelled") == 0) {
        free(status_copy);
        res_error(res, 409, "not_cancellable", "任务已结束，无法取消");
        return;
    }
    free(status_copy);
    Prep *u = db_prep(r->db, "UPDATE ai_tasks SET cancel_requested=1, updated_at=? WHERE id=?");
    db_bind_int(u, 1, now_s());
    db_bind_int(u, 2, id);
    db_done(u);
    db_finalize(u);
    Prep *p = db_prep(r->db, "UPDATE ai_tasks SET status='cancelled', updated_at=?, finished_at=?"
                             " WHERE id=? AND status='pending'");
    db_bind_int(p, 1, now_s());
    db_bind_int(p, 2, now_s());
    db_bind_int(p, 3, id);
    db_done(p);
    db_finalize(p);
    audit_log(r, "ai_task_cancel", "ai_task", id, "{}");
    tasks_wake();
    res_ok_json(res, "{\"cancelled\":true}");
}

static int load_task_result(HttpReq *r, HttpRes *res, long long id, char **status, Json **result)
{
    Prep *st = db_prep(r->db, "SELECT user_id,status,result FROM ai_tasks WHERE id=?");
    db_bind_int(st, 1, id);
    if (!st || db_step(st) != SQLITE_ROW) {
        db_finalize(st);
        res_error(res, 404, "not_found", "任务不存在");
        return 0;
    }
    long long owner = db_col_int(st, 0);
    *status = xstrdup(db_col_text(st, 1) ? db_col_text(st, 1) : "");
    const char *res_text = db_col_text(st, 2);
    *result = res_text ? json_parse(res_text, strlen(res_text), NULL) : NULL;
    db_finalize(st);
    if (owner != r->user->id) {
        free(*status);
        *status = NULL;
        json_free(*result);
        *result = NULL;
        res_error(res, 404, "not_found", "任务不存在");
        return 0;
    }
    return 1;
}

static void h_task_item_update(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    long long id = 0;
    long long idx = -1;
    str_to_ll(r->params[0], &id);
    str_to_ll(r->params[1], &idx);
    char *status = NULL;
    Json *result = NULL;
    if (!load_task_result(r, res, id, &status, &result))
        return;
    if (!result || strcmp(status, "success") != 0) {
        free(status);
        json_free(result);
        res_error(res, 409, "not_editable", "任务尚未完成，无法编辑");
        return;
    }
    Json *items = jarr(result, "items");
    Json *item = items ? jidx(items, (size_t)idx) : NULL;
    if (!item || idx < 0) {
        free(status);
        json_free(result);
        res_error(res, 404, "not_found", "题目不存在");
        return;
    }
    Json *j = req_json(r);
    if (!j) {
        free(status);
        json_free(result);
        res_error(res, 400, "bad_request", "请求格式错误");
        return;
    }
    /* merge editable fields into a copy */
    Json *merged = json_obj_new();
    const char *keys[] = {"type", "stem", "options", "answer", "explanation",
                          "knowledge_points", "grading_criteria", "case_sensitive"};
    for (int i = 0; i < 8; i++) {
        Json *v = jobj_get(j, keys[i]);
        if (v)
            json_obj_set(merged, keys[i], json_clone(v));
    }
    /* fill from original when absent */
    for (int i = 0; i < 8; i++) {
        if (!jobj_get(merged, keys[i])) {
            Json *v = jobj_get(item, keys[i]);
            if (v)
                json_obj_set(merged, keys[i], json_clone(v));
        }
    }
    json_free(j);
    char *err = NULL;
    Json *canon = validate_question(merged, NULL, &err);
    json_free(merged);
    if (!canon) {
        free(status);
        json_free(result);
        res_error(res, 422, "invalid_question", err ? err : "题目数据无效");
        free(err);
        return;
    }
    /* replace in array */
    json_free(items->items[(size_t)idx]);
    items->items[(size_t)idx] = canon;
    char *dump = json_dump(result);
    Prep *st = db_prep(r->db, "UPDATE ai_tasks SET result=?, updated_at=? WHERE id=?");
    db_bind_text(st, 1, dump);
    db_bind_int(st, 2, now_s());
    db_bind_int(st, 3, id);
    db_done(st);
    db_finalize(st);
    free(dump);
    json_free(result);
    free(status);
    res_ok_json(res, "{}");
}

static void h_task_item_delete(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    long long id = 0, idx = -1;
    str_to_ll(r->params[0], &id);
    str_to_ll(r->params[1], &idx);
    char *status = NULL;
    Json *result = NULL;
    if (!load_task_result(r, res, id, &status, &result))
        return;
    if (!result || strcmp(status, "success") != 0) {
        free(status);
        json_free(result);
        res_error(res, 409, "not_editable", "任务尚未完成，无法编辑");
        return;
    }
    Json *items = jarr(result, "items");
    if (!items || idx < 0 || (size_t)idx >= jlen(items)) {
        free(status);
        json_free(result);
        res_error(res, 404, "not_found", "题目不存在");
        return;
    }
    json_arr_remove(items, (size_t)idx);
    char *dump = json_dump(result);
    Prep *st = db_prep(r->db, "UPDATE ai_tasks SET result=?, updated_at=? WHERE id=?");
    db_bind_text(st, 1, dump);
    db_bind_int(st, 2, now_s());
    db_bind_int(st, 3, id);
    db_done(st);
    db_finalize(st);
    free(dump);
    json_free(result);
    free(status);
    res_ok_json(res, "{}");
}

static void h_task_confirm(HttpReq *r, HttpRes *res)
{
    if (!auth_require_login(r, res))
        return;
    long long id = 0;
    str_to_ll(r->params[0], &id);
    Prep *st = db_prep(r->db,
                       "SELECT user_id,kind,status,result,confirmed,params FROM ai_tasks WHERE id=?");
    db_bind_int(st, 1, id);
    if (!st || db_step(st) != SQLITE_ROW) {
        db_finalize(st);
        res_error(res, 404, "not_found", "任务不存在");
        return;
    }
    long long owner = db_col_int(st, 0);
    char *kind = xstrdup(db_col_text(st, 1) ? db_col_text(st, 1) : "");
    char *status = xstrdup(db_col_text(st, 2) ? db_col_text(st, 2) : "");
    const char *res_text = db_col_text(st, 3);
    Json *result = res_text ? json_parse(res_text, strlen(res_text), NULL) : NULL;
    long long confirmed = db_col_int(st, 4);
    const char *params_text = db_col_text(st, 5);
    Json *params = params_text ? json_parse(params_text, strlen(params_text), NULL) : NULL;
    db_finalize(st);
    if (owner != r->user->id) {
        free(kind);
        free(status);
        json_free(result);
        json_free(params);
        res_error(res, 404, "not_found", "任务不存在");
        return;
    }
    if (strcmp(status, "success") != 0 || confirmed || !result) {
        free(kind);
        free(status);
        json_free(result);
        json_free(params);
        res_error(res, 409, "not_confirmable", "任务不可确认入库或已入库");
        return;
    }
    Json *items = jarr(result, "items");
    if (!items || jlen(items) == 0) {
        free(kind);
        free(status);
        json_free(result);
        json_free(params);
        res_error(res, 409, "empty_result", "没有可入库的题目");
        return;
    }
    long long bank_id = 0;
    const char *source_type = NULL;
    if (strcmp(kind, "derive") == 0) {
        bank_id = derived_bank_for(r->db, r->user->id);
        source_type = "ai_derived";
    } else {
        bank_id = params ? jint(params, "bank_id", 0) : 0;
        source_type = "ai_text";
        if (!bank_id) {
            const char *bn = params ? jstr(params, "bank_name", NULL) : NULL;
            char *name = xstrdup(bn && *bn ? bn : "AI 生成题库");
            Prep *nb = db_prep(r->db,
                               "INSERT INTO banks(user_id,name,description,kind,created_at,updated_at)"
                               " VALUES(?,?,'由 AI 文本生成','normal',?,?)");
            db_bind_int(nb, 1, r->user->id);
            db_bind_text(nb, 2, name);
            db_bind_int(nb, 3, now_s());
            db_bind_int(nb, 4, now_s());
            if (db_done(nb))
                bank_id = db_lastid(r->db);
            db_finalize(nb);
            free(name);
        } else if (!bank_is_owned(r->db, bank_id, r->user->id, 0)) {
            free(kind);
            free(status);
            json_free(result);
            json_free(params);
            res_error(res, 404, "not_found", "目标题库不存在");
            return;
        }
    }
    if (!bank_id) {
        free(kind);
        free(status);
        json_free(result);
        json_free(params);
        res_error(res, 500, "server_error", "无法确定目标题库");
        return;
    }
    if (db_begin(r->db) != 0) {
        free(kind);
        free(status);
        json_free(result);
        json_free(params);
        res_error(res, 500, "server_error", "入库失败");
        return;
    }
    long long created = 0, skipped = 0;
    for (size_t i = 0; i < jlen(items); i++) {
        Json *it = jidx(items, i);
        char *err = NULL;
        Json *canon = validate_question(it, NULL, &err);
        free(err);
        if (!canon) {
            skipped++;
            continue;
        }
        long long origin = jint(it, "origin_question_id", 0);
        if (strcmp(kind, "derive") == 0 && origin > 0 &&
            !question_owned(r->db, origin, r->user->id, 0)) {
            origin = 0;
        }
        if (insert_question_row(r->db, r->user->id, bank_id, canon, source_type, origin, NULL) == 0)
            created++;
        else
            skipped++;
        json_free(canon);
    }
    Prep *upd = db_prep(r->db,
                        "UPDATE ai_tasks SET confirmed=1, result=NULL, updated_at=? WHERE id=? AND confirmed=0");
    db_bind_int(upd, 1, now_s());
    db_bind_int(upd, 2, id);
    db_done(upd);
    db_finalize(upd);
    audit_log(r, "ai_task_confirm", "ai_task", id, "{}");
    db_commit(r->db);
    free(kind);
    free(status);
    json_free(result);
    json_free(params);
    Sb b;
    sb_init(&b);
    sb_appendf(&b, "{\"created\":%lld,\"skipped\":%lld,\"bank_id\":%lld,\"items\":%lld}",
               created, skipped, bank_id, created + skipped);
    res_ok_json(res, b.p);
    sb_free(&b);
}

void aigen_register_routes(Router *rt)
{
    router_add(rt, "POST", "/api/ai/generate/text", h_task_create_text);
    router_add(rt, "POST", "/api/ai/derive", h_task_create_derive);
    router_add(rt, "GET", "/api/ai/tasks", h_task_list);
    router_add(rt, "GET", "/api/ai/tasks/:id", h_task_get);
    router_add(rt, "POST", "/api/ai/tasks/:id/cancel", h_task_cancel);
    router_add(rt, "PATCH", "/api/ai/tasks/:id/items/:idx", h_task_item_update);
    router_add(rt, "DELETE", "/api/ai/tasks/:id/items/:idx", h_task_item_delete);
    router_add(rt, "POST", "/api/ai/tasks/:id/confirm", h_task_confirm);
}
