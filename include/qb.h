/*
 * qbank - multi-user quiz / exam web application.
 * Core header: shared types, utilities, database, HTTP and feature APIs.
 */
#ifndef QB_H
#define QB_H

#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif

#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/types.h>
#include <time.h>

#include <sqlite3.h>

#define QB_VERSION "1.0.0"
#define QB_NAME "qbank"

/* ------------------------------------------------------------------ */
/* string builder                                                      */
/* ------------------------------------------------------------------ */
typedef struct {
    char *p;
    size_t len;
    size_t cap;
} Sb;

void sb_init(Sb *b);
void sb_free(Sb *b);
void sb_reset(Sb *b);
void sb_putc(Sb *b, char c);
void sb_append(Sb *b, const char *s);
void sb_appendn(Sb *b, const char *s, size_t n);
void sb_appendf(Sb *b, const char *fmt, ...);
void sb_json_str(Sb *b, const char *s);
void sb_json_strn(Sb *b, const char *s, size_t n);
void sb_json_key(Sb *b, const char *k);

/* ------------------------------------------------------------------ */
/* memory / strings                                                    */
/* ------------------------------------------------------------------ */
void *xmalloc(size_t n);
void *xcalloc(size_t n, size_t m);
void *xrealloc(void *p, size_t n);
char *xstrdup(const char *s);
char *xstrndup(const char *s, size_t n);
char *xasprintf(const char *fmt, ...);
void die(const char *fmt, ...);

char *str_trim(char *s);
int str_ieq(const char *a, const char *b);
int str_has_prefix(const char *s, const char *p);
int str_to_ll(const char *s, long long *out);
int str_to_int(const char *s, int *out);
int str_is_empty(const char *s);
char *str_lower(const char *s);

/* ------------------------------------------------------------------ */
/* time / random / hash / encoding                                     */
/* ------------------------------------------------------------------ */
long long now_s(void);
long long now_ms(void);
void iso8601_utc(long long t, char *out, size_t cap);
int rand_bytes(void *buf, size_t n);
char *rand_token(size_t nbytes); /* base64url, no padding */
void sha256_raw(const void *data, size_t len, unsigned char out[32]);
char *sha256_hex(const void *data, size_t len);
char *b64_encode(const unsigned char *data, size_t len);
unsigned char *b64_decode(const char *s, size_t *outlen);
char *b64url_encode(const unsigned char *data, size_t len);
unsigned char *b64url_decode(const char *s, size_t *outlen);
char *hmac_sha256_b64(const char *key, const char *msg);

/* ------------------------------------------------------------------ */
/* filesystem                                                          */
/* ------------------------------------------------------------------ */
char *path_join(const char *a, const char *b);
int mkdir_p(const char *path, int mode);
int file_read(const char *path, char **out, size_t *outlen, size_t max);
int file_write_atomic(const char *path, const void *data, size_t len);
int file_exists(const char *path);
long long file_size(const char *path);
int file_remove(const char *path);

/* ------------------------------------------------------------------ */
/* url helpers                                                         */
/* ------------------------------------------------------------------ */
char *url_decode(const char *s, size_t n);
char *url_encode(const char *s);

/* ------------------------------------------------------------------ */
/* JSON                                                                */
/* ------------------------------------------------------------------ */
typedef enum { J_NULL = 0, J_BOOL, J_NUM, J_STR, J_ARR, J_OBJ } JType;

typedef struct Json Json;
struct Json {
    JType t;
    int b;            /* boolean value */
    double num;
    char *s;          /* string value (NUL terminated) */
    size_t slen;
    Json **items;     /* array elements / object values */
    char **keys;      /* object keys */
    size_t n;
    size_t cap;
};

Json *json_parse(const char *text, size_t len, char **err);
void json_free(Json *j);
Json *json_obj_new(void);
Json *json_arr_new(void);
Json *json_clone(const Json *j);
Json *json_new_str(const char *s);
void json_obj_set(Json *obj, const char *key, Json *val); /* takes ownership */
void json_obj_set_str(Json *obj, const char *key, const char *val);
void json_obj_set_int(Json *obj, const char *key, long long v);
void json_obj_set_bool(Json *obj, const char *key, int v);
Json *json_obj_new_str(const char *key, const char *val);
void json_arr_push(Json *arr, Json *val); /* takes ownership */
void json_arr_remove(Json *arr, size_t idx); /* frees */
Json *jobj_get(const Json *j, const char *key);
const char *jstr(const Json *j, const char *key, const char *def);
long long jint(const Json *j, const char *key, long long def);
double jnum(const Json *j, const char *key, double def);
int jbool(const Json *j, const char *key, int def);
Json *jarr(const Json *j, const char *key);
Json *jidx(const Json *j, size_t i);
size_t jlen(const Json *j);
char *json_dump(const Json *j);

/* ------------------------------------------------------------------ */
/* database                                                            */
/* ------------------------------------------------------------------ */
typedef struct Db Db;
typedef sqlite3_stmt Prep;

void db_init(const char *path, int pool_size);
void db_shutdown(void);
Db *db_acquire(void);
void db_release(Db *db);
sqlite3 *db_sql(Db *db);
int db_exec(Db *db, const char *sql);
int db_execf(Db *db, const char *fmt, ...);
Prep *db_prep(Db *db, const char *sql);
void db_bind_text(Prep *st, int idx, const char *v);
void db_bind_textn(Prep *st, int idx, const char *v, size_t n);
void db_bind_int(Prep *st, int idx, long long v);
void db_bind_null(Prep *st, int idx);
int db_step(Prep *st);
int db_done(Prep *st);
void db_reset(Prep *st);
void db_finalize(Prep *st);
long long db_lastid(Db *db);
int db_changes(Db *db);
const char *db_col_text(Prep *st, int i);
long long db_col_int(Prep *st, int i);
int db_col_is_null(Prep *st, int i);
int db_begin(Db *db);
int db_commit(Db *db);
void db_rollback(Db *db);
char *db_escape(const char *s); /* quoted SQL literal, caller frees */

/* ------------------------------------------------------------------ */
/* configuration / logging                                             */
/* ------------------------------------------------------------------ */
typedef struct {
    int port;
    char *data_dir;
    char *db_path;
    char *web_dir;
    char *backup_dir;
    char *upload_dir;
    int cookie_secure;
    long long session_ttl;
    size_t max_upload;
    int ai_timeout;
    int workers;
    char *admin_user;
    char *admin_pass;
    int backup_keep;
    int allow_private_ai;  /* test-only override for AI SSRF guard */
    char *ai_ports;
} Cfg;

extern Cfg g_cfg;

void log_info(const char *fmt, ...);
void log_warn(const char *fmt, ...);
void log_error(const char *fmt, ...);

/* ------------------------------------------------------------------ */
/* HTTP                                                                */
/* ------------------------------------------------------------------ */
typedef struct HttpReq HttpReq;
typedef struct HttpRes HttpRes;
typedef struct User User;
typedef struct Session Session;

struct Session {
    long long id;
    long long user_id;
    char *csrf;
    long long expires_at;
};

struct User {
    long long id;
    char *username;
    char *role;
    char *status;
    long long created_at;
};

typedef struct {
    char *name;
    char *value;
} Hdr;

struct HttpReq {
    char *method;
    char *path;
    char *query;
    Hdr *hdrs;
    int nhdrs;
    char *body;
    size_t body_len;
    char *ip;
    Db *db;
    User *user;
    Session *sess;
    const char *params[8];
    int nparams;
};

struct HttpRes {
    int status;
    Sb body;
    char *ctype;
    char *headers; /* raw "Name: value\r\n" lines */
    int fd;
    off_t fd_off;
    size_t fd_len;
    int is_file;
};

typedef void (*Handler)(HttpReq *r, HttpRes *res);

typedef struct Route {
    char *method;
    char *pattern;
    Handler fn;
    struct Route *next;
} Route;

typedef struct {
    Route *head;
} Router;

void router_add(Router *rt, const char *method, const char *pattern, Handler fn);
void router_dispatch(Router *rt, HttpReq *r, HttpRes *res);
void http_server_run(Router *rt);
void http_server_stop(void);
int http_server_listen(int port);

void res_init(HttpRes *res);
void res_free(HttpRes *res);
void res_json(HttpRes *res, int status, const char *json);
void res_json_sb(HttpRes *res, int status, Sb *sb);
void res_error(HttpRes *res, int status, const char *code, const char *msg);
void res_ok_json(HttpRes *res, const char *data_json);
void res_file(HttpRes *res, const char *path, const char *ctype);
void res_add_header(HttpRes *res, const char *line);
void res_redirect(HttpRes *res, const char *location);

char *qget(HttpReq *r, const char *key);
Json *req_json(HttpReq *r);
const char *req_header(HttpReq *r, const char *name);
char *req_cookie(HttpReq *r, const char *name);
int req_is_state_changing(HttpReq *r);

int rate_allow(const char *bucket, const char *ip, int limit, int window_sec);
int client_ip_is_public(const char *ip);

/* ------------------------------------------------------------------ */
/* auth                                                                */
/* ------------------------------------------------------------------ */
void auth_register_routes(Router *rt);
int auth_load(HttpReq *r); /* 0 = no session */
int auth_require_login(HttpReq *r, HttpRes *res);
int auth_require_admin(HttpReq *r, HttpRes *res);
int auth_csrf_ok(HttpReq *r, HttpRes *res);
char *auth_hash_password(const char *pw);
int auth_verify_password(const char *hash, const char *pw);
void auth_set_cookie(HttpRes *res, const char *token, long long max_age);
void auth_clear_cookie(HttpRes *res);
void audit_log(HttpReq *r, const char *action, const char *target_type, long long target_id, const char *detail_json);
void audit_log_sys(Db *db, long long actor_id, const char *action, const char *target_type,
                   long long target_id, const char *detail_json, const char *ip);

/* crypto */
int crypto_init(void);
char *crypto_encrypt(const char *plain);
char *crypto_decrypt(const char *encoded);
void auth_touch_session(HttpReq *r);
void auth_start_cleanup(void);
void auth_stop_cleanup(void);

/* ------------------------------------------------------------------ */
/* questions / banks                                                   */
/* ------------------------------------------------------------------ */
typedef enum {
    QT_SINGLE = 0,
    QT_MULTI,
    QT_JUDGE,
    QT_FILL,
    QT_SHORT,
    QT_INVALID = -1
} QType;

QType qtype_parse(const char *s);
const char *qtype_name(QType t);
int grade_rule(QType t, Json *question, Json *answer); /* 1 correct, 0 wrong, -1 undecided */
int answer_is_empty(Json *answer);
void banks_register_routes(Router *rt);
int bank_is_owned(Db *db, long long bank_id, long long user_id, int is_admin);
int question_owned(Db *db, long long qid, long long user_id, int is_admin);
char *question_json_by_id(Db *db, long long qid);
Json *validate_question(Json *in, const char *forced_type, char **err);
void apply_wrong_state(Db *db, long long user_id, long long qid, int is_correct);
int record_attempt(Db *db, long long user_id, long long qid, long long bank_id,
                   long long exam_id, long long session_id, const char *answer_json,
                   int is_correct, const char *graded_by, const char *client_submission_id,
                   long long *attempt_id_out);
int question_delete_cascade(Db *db, long long qid);
int bank_delete_cascade(Db *db, long long bank_id);
void question_reset_history(Db *db, long long qid);
void user_delete_cascade(Db *db, long long user_id);

/* ------------------------------------------------------------------ */
/* practice / wrong book                                               */
/* ------------------------------------------------------------------ */
void practice_register_routes(Router *rt);
void wrongbook_register_routes(Router *rt);

/* ------------------------------------------------------------------ */
/* exams                                                               */
/* ------------------------------------------------------------------ */
void exams_register_routes(Router *rt);
void exams_start_sweeper(void);
void exams_stop_sweeper(void);

/* ------------------------------------------------------------------ */
/* AI                                                                  */
/* ------------------------------------------------------------------ */
typedef struct {
    char *base_url;
    char *api_key;
    char *model;
    int enabled;
    char *source;
} AiCred;

int ai_effective_config(Db *db, long long user_id, AiCred *out);
int ai_validate_base_url(const char *base_url, char **err);
void ai_cred_free(AiCred *c);
void ai_register_routes(Router *rt);
int ai_chat(Db *db, long long user_id, const char *kind, const char *system_prompt,
            const char *user_prompt, char **out_text, char **out_err);
Json *ai_extract_json(const char *text);
int ai_grade_short(Db *db, long long user_id, Json *question, Json *answer,
                   char **reason_out, char **reference_out, char **err_out);
void ai_mask_key(const char *key, char *out, size_t cap);

/* async AI tasks */
void tasks_init(void);
void tasks_shutdown(void);
void tasks_wake(void);
int tasks_worker_count(void);

/* ------------------------------------------------------------------ */
/* admin / stats / export / backup                                     */
/* ------------------------------------------------------------------ */
void admin_register_routes(Router *rt);
void aigen_register_routes(Router *rt);
void appeals_register_routes(Router *rt);
void stats_register_routes(Router *rt);
void backup_init(void);
void backup_shutdown(void);
void backup_register_routes(Router *rt);
int backup_run(const char *kind, char **out_name, char **err);

/* ------------------------------------------------------------------ */
/* server bootstrap                                                    */
/* ------------------------------------------------------------------ */
void config_load(void);
void db_migrate(void);
void seed_admin(void);

#endif /* QB_H */
