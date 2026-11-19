#include "qb.h"

#include <errno.h>
#include <pthread.h>
#include <sys/stat.h>
#include <unistd.h>

typedef struct {
    sqlite3 *db;
    int in_use;
} Conn;

static Conn *g_pool;
static int g_pool_size;
static pthread_mutex_t g_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t g_cv;
static int g_ready;

static const char *SCHEMA_V1 =
    "PRAGMA journal_mode=WAL;"
    "CREATE TABLE IF NOT EXISTS users("
    " id INTEGER PRIMARY KEY AUTOINCREMENT,"
    " username TEXT NOT NULL UNIQUE,"
    " password_hash TEXT NOT NULL,"
    " role TEXT NOT NULL DEFAULT 'user' CHECK(role IN ('admin','user')),"
    " status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('active','disabled')),"
    " created_at INTEGER NOT NULL,"
    " updated_at INTEGER NOT NULL);"

    "CREATE TABLE IF NOT EXISTS sessions("
    " id INTEGER PRIMARY KEY AUTOINCREMENT,"
    " user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,"
    " token_hash TEXT NOT NULL UNIQUE,"
    " csrf TEXT NOT NULL,"
    " created_at INTEGER NOT NULL,"
    " expires_at INTEGER NOT NULL,"
    " last_seen INTEGER NOT NULL,"
    " ip TEXT,"
    " user_agent TEXT);"
    "CREATE INDEX IF NOT EXISTS idx_sessions_user ON sessions(user_id);"

    "CREATE TABLE IF NOT EXISTS user_settings("
    " user_id INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,"
    " wrong_threshold INTEGER NOT NULL DEFAULT 3,"
    " derived_enabled INTEGER NOT NULL DEFAULT 0,"
    " theme TEXT NOT NULL DEFAULT 'system',"
    " updated_at INTEGER NOT NULL);"

    "CREATE TABLE IF NOT EXISTS ai_configs("
    " id INTEGER PRIMARY KEY AUTOINCREMENT,"
    " user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,"
    " scope TEXT NOT NULL CHECK(scope IN ('admin','user')),"
    " base_url TEXT NOT NULL,"
    " model TEXT NOT NULL,"
    " api_key_enc TEXT,"
    " enabled INTEGER NOT NULL DEFAULT 1,"
    " updated_at INTEGER NOT NULL,"
    " updated_by INTEGER,"
    " UNIQUE(user_id, scope));"

    "CREATE TABLE IF NOT EXISTS banks("
    " id INTEGER PRIMARY KEY AUTOINCREMENT,"
    " user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,"
    " name TEXT NOT NULL,"
    " description TEXT NOT NULL DEFAULT '',"
    " kind TEXT NOT NULL DEFAULT 'normal' CHECK(kind IN ('normal','derived')),"
    " created_at INTEGER NOT NULL,"
    " updated_at INTEGER NOT NULL);"
    "CREATE INDEX IF NOT EXISTS idx_banks_user ON banks(user_id);"

    "CREATE TABLE IF NOT EXISTS questions("
    " id INTEGER PRIMARY KEY AUTOINCREMENT,"
    " bank_id INTEGER NOT NULL REFERENCES banks(id) ON DELETE CASCADE,"
    " user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,"
    " type TEXT NOT NULL CHECK(type IN ('single','multi','judge','fill','short')),"
    " stem TEXT NOT NULL,"
    " options TEXT,"
    " answer TEXT NOT NULL,"
    " explanation TEXT NOT NULL DEFAULT '',"
    " knowledge_points TEXT NOT NULL DEFAULT '[]',"
    " source_type TEXT NOT NULL DEFAULT 'manual'"
    "   CHECK(source_type IN ('manual','ai_text','ai_derived')),"
    " origin_question_id INTEGER REFERENCES questions(id) ON DELETE CASCADE,"
    " grading_criteria TEXT NOT NULL DEFAULT '',"
    " case_sensitive INTEGER NOT NULL DEFAULT 0,"
    " created_at INTEGER NOT NULL,"
    " updated_at INTEGER NOT NULL);"
    "CREATE INDEX IF NOT EXISTS idx_questions_bank ON questions(bank_id);"
    "CREATE INDEX IF NOT EXISTS idx_questions_user ON questions(user_id);"
    "CREATE INDEX IF NOT EXISTS idx_questions_origin ON questions(origin_question_id);"

    "CREATE TABLE IF NOT EXISTS practice_sessions("
    " id INTEGER PRIMARY KEY AUTOINCREMENT,"
    " user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,"
    " bank_id INTEGER REFERENCES banks(id) ON DELETE CASCADE,"
    " created_at INTEGER NOT NULL,"
    " last_active INTEGER NOT NULL);"

    "CREATE TABLE IF NOT EXISTS attempts("
    " id INTEGER PRIMARY KEY AUTOINCREMENT,"
    " user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,"
    " question_id INTEGER NOT NULL REFERENCES questions(id) ON DELETE CASCADE,"
    " bank_id INTEGER NOT NULL,"
    " exam_id INTEGER,"
    " practice_session_id INTEGER,"
    " answer TEXT NOT NULL,"
    " is_correct INTEGER NOT NULL,"
    " graded_by TEXT NOT NULL DEFAULT 'rule' CHECK(graded_by IN ('rule','ai')),"
    " client_submission_id TEXT,"
    " created_at INTEGER NOT NULL);"
    "CREATE UNIQUE INDEX IF NOT EXISTS idx_attempts_idem ON attempts(user_id, client_submission_id)"
    " WHERE client_submission_id IS NOT NULL;"
    "CREATE INDEX IF NOT EXISTS idx_attempts_user_time ON attempts(user_id, created_at);"
    "CREATE INDEX IF NOT EXISTS idx_attempts_question ON attempts(question_id);"

    "CREATE TABLE IF NOT EXISTS wrong_entries("
    " id INTEGER PRIMARY KEY AUTOINCREMENT,"
    " user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,"
    " question_id INTEGER NOT NULL REFERENCES questions(id) ON DELETE CASCADE,"
    " kind TEXT NOT NULL CHECK(kind IN ('normal','derived')),"
    " wrong_count INTEGER NOT NULL DEFAULT 0,"
    " last_wrong_at INTEGER,"
    " streak_correct INTEGER NOT NULL DEFAULT 0,"
    " mastered INTEGER NOT NULL DEFAULT 0,"
    " active INTEGER NOT NULL DEFAULT 1,"
    " created_at INTEGER NOT NULL,"
    " updated_at INTEGER NOT NULL,"
    " UNIQUE(user_id, question_id));"
    "CREATE INDEX IF NOT EXISTS idx_wrong_user ON wrong_entries(user_id, kind, active);"

    "CREATE TABLE IF NOT EXISTS origin_derived_stats("
    " user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,"
    " origin_id INTEGER NOT NULL REFERENCES questions(id) ON DELETE CASCADE,"
    " correct_total INTEGER NOT NULL DEFAULT 0,"
    " wrong_total INTEGER NOT NULL DEFAULT 0,"
    " mastered INTEGER NOT NULL DEFAULT 0,"
    " updated_at INTEGER NOT NULL,"
    " PRIMARY KEY(user_id, origin_id));"

    "CREATE TABLE IF NOT EXISTS exams("
    " id INTEGER PRIMARY KEY AUTOINCREMENT,"
    " user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,"
    " bank_id INTEGER NOT NULL REFERENCES banks(id) ON DELETE CASCADE,"
    " question_count INTEGER NOT NULL,"
    " duration_sec INTEGER NOT NULL,"
    " started_at INTEGER NOT NULL,"
    " ends_at INTEGER NOT NULL,"
    " submitted_at INTEGER,"
    " auto_submitted INTEGER NOT NULL DEFAULT 0,"
    " status TEXT NOT NULL DEFAULT 'in_progress' CHECK(status IN ('in_progress','submitted')),"
    " correct_count INTEGER NOT NULL DEFAULT 0,"
    " total INTEGER NOT NULL DEFAULT 0,"
    " created_at INTEGER NOT NULL);"
    "CREATE UNIQUE INDEX IF NOT EXISTS idx_exams_active ON exams(user_id) WHERE status='in_progress';"

    "CREATE TABLE IF NOT EXISTS exam_items("
    " id INTEGER PRIMARY KEY AUTOINCREMENT,"
    " exam_id INTEGER NOT NULL REFERENCES exams(id) ON DELETE CASCADE,"
    " question_id INTEGER,"
    " position INTEGER NOT NULL,"
    " snapshot TEXT NOT NULL,"
    " answer TEXT,"
    " is_correct INTEGER,"
    " graded_by TEXT NOT NULL DEFAULT 'rule',"
    " answered_at INTEGER);"
    "CREATE INDEX IF NOT EXISTS idx_exam_items_exam ON exam_items(exam_id);"

    "CREATE TABLE IF NOT EXISTS appeals("
    " id INTEGER PRIMARY KEY AUTOINCREMENT,"
    " user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,"
    " question_id INTEGER NOT NULL REFERENCES questions(id) ON DELETE CASCADE,"
    " attempt_id INTEGER REFERENCES attempts(id) ON DELETE CASCADE,"
    " reason TEXT NOT NULL,"
    " status TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','accepted','rejected')),"
    " resolution TEXT NOT NULL DEFAULT '',"
    " handled_by INTEGER,"
    " handled_at INTEGER,"
    " created_at INTEGER NOT NULL);"
    "CREATE INDEX IF NOT EXISTS idx_appeals_status ON appeals(status);"

    "CREATE TABLE IF NOT EXISTS ai_tasks("
    " id INTEGER PRIMARY KEY AUTOINCREMENT,"
    " user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,"
    " kind TEXT NOT NULL CHECK(kind IN ('text','derive')),"
    " status TEXT NOT NULL DEFAULT 'pending'"
    "   CHECK(status IN ('pending','running','success','failed','cancelled')),"
    " params TEXT NOT NULL,"
    " progress INTEGER NOT NULL DEFAULT 0,"
    " total INTEGER NOT NULL DEFAULT 0,"
    " confirmed INTEGER NOT NULL DEFAULT 0,"
    " result TEXT,"
    " error TEXT,"
    " cancel_requested INTEGER NOT NULL DEFAULT 0,"
    " created_at INTEGER NOT NULL,"
    " updated_at INTEGER NOT NULL,"
    " finished_at INTEGER);"
    "CREATE INDEX IF NOT EXISTS idx_ai_tasks_user ON ai_tasks(user_id, created_at);"

    "CREATE TABLE IF NOT EXISTS uploads("
    " id INTEGER PRIMARY KEY AUTOINCREMENT,"
    " user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,"
    " task_id INTEGER,"
    " filename TEXT NOT NULL,"
    " stored_path TEXT,"
    " size INTEGER NOT NULL,"
    " keep_file INTEGER NOT NULL DEFAULT 0,"
    " created_at INTEGER NOT NULL);"

    "CREATE TABLE IF NOT EXISTS ai_logs("
    " id INTEGER PRIMARY KEY AUTOINCREMENT,"
    " user_id INTEGER REFERENCES users(id) ON DELETE CASCADE,"
    " kind TEXT NOT NULL,"
    " model TEXT,"
    " duration_ms INTEGER NOT NULL DEFAULT 0,"
    " success INTEGER NOT NULL,"
    " status_code INTEGER,"
    " error TEXT,"
    " created_at INTEGER NOT NULL);"
    "CREATE INDEX IF NOT EXISTS idx_ai_logs_user ON ai_logs(user_id, created_at);"

    "CREATE TABLE IF NOT EXISTS audit_logs("
    " id INTEGER PRIMARY KEY AUTOINCREMENT,"
    " actor_id INTEGER,"
    " actor_name TEXT,"
    " action TEXT NOT NULL,"
    " target_type TEXT,"
    " target_id INTEGER,"
    " detail TEXT,"
    " ip TEXT,"
    " created_at INTEGER NOT NULL);"
    "CREATE INDEX IF NOT EXISTS idx_audit_time ON audit_logs(created_at);"

    "CREATE TABLE IF NOT EXISTS backups("
    " id INTEGER PRIMARY KEY AUTOINCREMENT,"
    " filename TEXT NOT NULL,"
    " path TEXT NOT NULL,"
    " size INTEGER NOT NULL,"
    " sha256 TEXT NOT NULL,"
    " kind TEXT NOT NULL CHECK(kind IN ('auto','manual')),"
    " status TEXT NOT NULL DEFAULT 'ok',"
    " created_at INTEGER NOT NULL);"

    "CREATE TABLE IF NOT EXISTS events("
    " id INTEGER PRIMARY KEY AUTOINCREMENT,"
    " level TEXT NOT NULL DEFAULT 'error',"
    " source TEXT NOT NULL,"
    " message TEXT NOT NULL,"
    " detail TEXT,"
    " created_at INTEGER NOT NULL);"
    "CREATE INDEX IF NOT EXISTS idx_events_time ON events(created_at);";

static void conn_setup(sqlite3 *db)
{
    sqlite3_exec(db, "PRAGMA journal_mode=WAL;", NULL, NULL, NULL);
    sqlite3_busy_timeout(db, 5000);
    sqlite3_exec(db, "PRAGMA foreign_keys=ON;", NULL, NULL, NULL);
    sqlite3_exec(db, "PRAGMA synchronous=NORMAL;", NULL, NULL, NULL);
    sqlite3_exec(db, "PRAGMA temp_store=MEMORY;", NULL, NULL, NULL);
}

void db_init(const char *path, int pool_size)
{
    if (pool_size < 2)
        pool_size = 2;
    if (pool_size > 32)
        pool_size = 32;
    g_pool = xcalloc((size_t)pool_size, sizeof(Conn));
    g_pool_size = pool_size;
    pthread_cond_init(&g_cv, NULL);

    for (int i = 0; i < pool_size; i++) {
        int rc = sqlite3_open_v2(path, &g_pool[i].db,
                                 SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE |
                                     SQLITE_OPEN_FULLMUTEX,
                                 NULL);
        if (rc != SQLITE_OK) {
            log_error("cannot open database %s: %s", path,
                      g_pool[i].db ? sqlite3_errmsg(g_pool[i].db) : "unknown");
            die("database open failed");
        }
        conn_setup(g_pool[i].db);
    }
    g_ready = 1;
    log_info("database opened: %s (pool=%d)", path, pool_size);
}

void db_shutdown(void)
{
    if (!g_pool)
        return;
    pthread_mutex_lock(&g_mu);
    for (int i = 0; i < g_pool_size; i++) {
        if (g_pool[i].db) {
            sqlite3_close(g_pool[i].db);
            g_pool[i].db = NULL;
        }
    }
    pthread_mutex_unlock(&g_mu);
    free(g_pool);
    g_pool = NULL;
    g_ready = 0;
}

Db *db_acquire(void)
{
    if (!g_ready)
        die("database not initialized");
    pthread_mutex_lock(&g_mu);
    int idx = -1;
    while (idx < 0) {
        for (int i = 0; i < g_pool_size; i++) {
            if (!g_pool[i].in_use) {
                g_pool[i].in_use = 1;
                idx = i;
                break;
            }
        }
        if (idx < 0)
            pthread_cond_wait(&g_cv, &g_mu);
    }
    pthread_mutex_unlock(&g_mu);
    if (idx < 0)
        die("no database connection available");
    return (Db *)&g_pool[idx];
}

void db_release(Db *db)
{
    if (!db)
        return;
    Conn *c = (Conn *)db;
    pthread_mutex_lock(&g_mu);
    c->in_use = 0;
    pthread_cond_signal(&g_cv);
    pthread_mutex_unlock(&g_mu);
}

sqlite3 *db_sql(Db *db)
{
    return ((Conn *)db)->db;
}

int db_exec(Db *db, const char *sql)
{
    char *err = NULL;
    int rc = sqlite3_exec(db_sql(db), sql, NULL, NULL, &err);
    if (rc != SQLITE_OK) {
        log_error("sql error: %s (sql: %.200s)", err ? err : "?", sql);
        sqlite3_free(err);
        return -1;
    }
    return 0;
}

int db_execf(Db *db, const char *fmt, ...)
{
    va_list ap;
    va_start(ap, fmt);
    char *sql = NULL;
    if (vasprintf(&sql, fmt, ap) < 0)
        die("vasprintf");
    va_end(ap);
    int rc = db_exec(db, sql);
    free(sql);
    return rc;
}

Prep *db_prep(Db *db, const char *sql)
{
    sqlite3_stmt *st = NULL;
    int rc = sqlite3_prepare_v2(db_sql(db), sql, -1, &st, NULL);
    if (rc != SQLITE_OK) {
        log_error("prepare failed: %s (sql: %.200s)", sqlite3_errmsg(db_sql(db)), sql);
        return NULL;
    }
    return st;
}

void db_bind_text(Prep *st, int idx, const char *v)
{
    if (!st)
        return;
    if (v)
        sqlite3_bind_text(st, idx, v, -1, SQLITE_TRANSIENT);
    else
        sqlite3_bind_null(st, idx);
}

void db_bind_textn(Prep *st, int idx, const char *v, size_t n)
{
    if (!st)
        return;
    if (v)
        sqlite3_bind_text(st, idx, v, (int)n, SQLITE_TRANSIENT);
    else
        sqlite3_bind_null(st, idx);
}

void db_bind_int(Prep *st, int idx, long long v)
{
    if (st)
        sqlite3_bind_int64(st, idx, v);
}

void db_bind_null(Prep *st, int idx)
{
    if (st)
        sqlite3_bind_null(st, idx);
}

int db_step(Prep *st)
{
    return st ? sqlite3_step(st) : SQLITE_ERROR;
}

int db_done(Prep *st)
{
    return db_step(st) == SQLITE_DONE;
}

void db_reset(Prep *st)
{
    if (st) {
        sqlite3_reset(st);
        sqlite3_clear_bindings(st);
    }
}

void db_finalize(Prep *st)
{
    if (st)
        sqlite3_finalize(st);
}

long long db_lastid(Db *db)
{
    return sqlite3_last_insert_rowid(db_sql(db));
}

int db_changes(Db *db)
{
    return sqlite3_changes(db_sql(db));
}

const char *db_col_text(Prep *st, int i)
{
    return (const char *)sqlite3_column_text(st, i);
}

long long db_col_int(Prep *st, int i)
{
    return sqlite3_column_int64(st, i);
}

int db_col_is_null(Prep *st, int i)
{
    return sqlite3_column_type(st, i) == SQLITE_NULL;
}

int db_begin(Db *db)
{
    return db_exec(db, "BEGIN IMMEDIATE");
}

int db_commit(Db *db)
{
    return db_exec(db, "COMMIT");
}

void db_rollback(Db *db)
{
    db_exec(db, "ROLLBACK");
}

char *db_escape(const char *s)
{
    Sb b;
    sb_init(&b);
    sb_putc(&b, '\'');
    for (const char *p = s; p && *p; p++) {
        if (*p == '\'')
            sb_append(&b, "''");
        else
            sb_putc(&b, *p);
    }
    sb_putc(&b, '\'');
    if (!b.p)
        return xstrdup("''");
    return b.p;
}

void db_migrate(void)
{
    Db *db = db_acquire();
    int version = 0;
    Prep *st = db_prep(db, "PRAGMA user_version");
    if (st && db_step(st) == SQLITE_ROW)
        version = (int)db_col_int(st, 0);
    db_finalize(st);

    if (version < 1) {
        if (db_exec(db, "BEGIN IMMEDIATE") != 0) {
            db_release(db);
            die("cannot start migration transaction");
        }
        if (db_exec(db, SCHEMA_V1) != 0) {
            db_rollback(db);
            db_release(db);
            die("schema migration failed");
        }
        db_exec(db, "PRAGMA user_version=1");
        if (db_commit(db) != 0) {
            db_release(db);
            die("schema migration commit failed");
        }
        log_info("database schema migrated to version 1");
        version = 1;
    }
    db_release(db);
    if (version > 1)
        log_warn("database schema version %d is newer than this binary", version);
}

void seed_admin(void)
{
    if (!g_cfg.admin_user || !*g_cfg.admin_user || !g_cfg.admin_pass ||
        !*g_cfg.admin_pass)
        return;
    Db *db = db_acquire();
    Prep *st = db_prep(db, "SELECT COUNT(*) FROM users");
    long long n = 0;
    if (st && db_step(st) == SQLITE_ROW)
        n = db_col_int(st, 0);
    db_finalize(st);
    if (n == 0) {
        char *hash = auth_hash_password(g_cfg.admin_pass);
        st = db_prep(db, "INSERT INTO users(username,password_hash,role,status,created_at,updated_at)"
                        " VALUES(?,?,'admin','active',?,?)");
        db_bind_text(st, 1, g_cfg.admin_user);
        db_bind_text(st, 2, hash);
        db_bind_int(st, 3, now_s());
        db_bind_int(st, 4, now_s());
        if (db_done(st)) {
            long long uid = db_lastid(db);
            Prep *s2 = db_prep(db, "INSERT OR IGNORE INTO user_settings(user_id,updated_at) VALUES(?,?)");
            db_bind_int(s2, 1, uid);
            db_bind_int(s2, 2, now_s());
            db_done(s2);
            db_finalize(s2);
            log_info("initial administrator '%s' created", g_cfg.admin_user);
            free(hash);
        } else {
            log_error("failed to create initial administrator");
            free(hash);
        }
        db_finalize(st);
    }
    db_release(db);
}
