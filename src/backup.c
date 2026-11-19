#include "qb.h"

#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <sys/stat.h>
#include <unistd.h>

#define BACKUP_INTERVAL 7 * 86400
#define BACKUP_KEEP_DEFAULT 4

static pthread_t g_thread;
static volatile int g_stop;

static void event_record(Db *db, const char *level, const char *source, const char *message,
                         const char *detail)
{
    Prep *st = db_prep(db,
                       "INSERT INTO events(level,source,message,detail,created_at) VALUES(?,?,?,?,?)");
    db_bind_text(st, 1, level);
    db_bind_text(st, 2, source);
    db_bind_text(st, 3, message);
    db_bind_text(st, 4, detail);
    db_bind_int(st, 5, now_s());
    db_done(st);
    db_finalize(st);
}

static char *sha256_file(const char *path)
{
    char *data = NULL;
    size_t len = 0;
    if (file_read(path, &data, &len, 0) != 0)
        return NULL;
    char *hex = sha256_hex(data, len);
    free(data);
    return hex;
}

/* Create a consistent SQLite backup using the online backup API. */
int backup_run(const char *kind, char **out_name, char **err)
{
    *out_name = NULL;
    *err = NULL;
    mkdir_p(g_cfg.backup_dir, 0700);
    long long ts = now_s();
    char stamp[32];
    time_t t = (time_t)ts;
    struct tm tmv;
    gmtime_r(&t, &tmv);
    strftime(stamp, sizeof(stamp), "%Y%m%d-%H%M%S", &tmv);
    char *fname = xasprintf("qbank-%s-%s.db", stamp, kind);
    char *path = path_join(g_cfg.backup_dir, fname);

    sqlite3 *src = NULL;
    sqlite3 *dst = NULL;
    int rc = sqlite3_open_v2(g_cfg.db_path, &src, SQLITE_OPEN_READONLY, NULL);
    if (rc != SQLITE_OK) {
        if (src)
            sqlite3_close(src);
        rc = sqlite3_open_v2(g_cfg.db_path, &src, SQLITE_OPEN_READWRITE, NULL);
    }
    if (rc != SQLITE_OK) {
        if (src)
            sqlite3_close(src);
        *err = xstrdup("无法打开数据库进行备份");
        free(fname);
        free(path);
        return -1;
    }
    unlink(path);
    rc = sqlite3_open_v2(path, &dst, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, NULL);
    if (rc != SQLITE_OK) {
        sqlite3_close(src);
        if (dst)
            sqlite3_close(dst);
        *err = xstrdup("无法创建备份文件");
        free(fname);
        free(path);
        return -1;
    }
    sqlite3_backup *bk = sqlite3_backup_init(dst, "main", src, "main");
    if (!bk) {
        *err = xstrdup("初始化备份失败");
        sqlite3_close(dst);
        sqlite3_close(src);
        free(fname);
        free(path);
        return -1;
    }
    int step_rc;
    do {
        step_rc = sqlite3_backup_step(bk, 256);
        if (step_rc == SQLITE_BUSY || step_rc == SQLITE_LOCKED)
            sqlite3_sleep(50);
    } while (step_rc == SQLITE_OK || step_rc == SQLITE_BUSY || step_rc == SQLITE_LOCKED);
    int finish_rc = sqlite3_backup_finish(bk);
    sqlite3_close(dst);
    sqlite3_close(src);
    if (step_rc != SQLITE_DONE || finish_rc != SQLITE_OK) {
        *err = xstrdup("备份数据库失败");
        file_remove(path);
        free(fname);
        free(path);
        return -1;
    }
    long long size = file_size(path);
    char *hash = sha256_file(path);

    Db *db = db_acquire();
    Prep *st = db_prep(db,
                       "INSERT INTO backups(filename,path,size,sha256,kind,status,created_at)"
                       " VALUES(?,?,?,?,?,'ok',?)");
    db_bind_text(st, 1, fname);
    db_bind_text(st, 2, path);
    db_bind_int(st, 3, size);
    db_bind_text(st, 4, hash ? hash : "");
    db_bind_text(st, 5, kind);
    db_bind_int(st, 6, ts);
    int ok = db_done(st);
    db_finalize(st);
    free(hash);
    if (!ok) {
        *err = xstrdup("记录备份元数据失败");
        db_release(db);
        free(fname);
        free(path);
        return -1;
    }
    /* retention: keep newest N automatic backups */
    if (strcmp(kind, "auto") == 0) {
        int keep = g_cfg.backup_keep > 0 ? g_cfg.backup_keep : BACKUP_KEEP_DEFAULT;
        Prep *sel = db_prep(db,
                            "SELECT id,path FROM backups WHERE kind='auto' ORDER BY id DESC");
        int idx = 0;
        long long ids[256];
        char *paths[256];
        int n = 0;
        while (sel && db_step(sel) == SQLITE_ROW) {
            if (idx >= keep && n < 256) {
                ids[n] = db_col_int(sel, 0);
                paths[n] = xstrdup(db_col_text(sel, 1) ? db_col_text(sel, 1) : "");
                n++;
            }
            idx++;
        }
        db_finalize(sel);
        for (int i = 0; i < n; i++) {
            file_remove(paths[i]);
            Prep *del = db_prep(db, "DELETE FROM backups WHERE id=?");
            db_bind_int(del, 1, ids[i]);
            db_done(del);
            db_finalize(del);
            free(paths[i]);
        }
    }
    db_release(db);
    *out_name = fname;
    log_info("backup created: %s (%lld bytes)", path, size);
    free(path);
    return 0;
}

static void *backup_main(void *arg)
{
    (void)arg;
    while (!g_stop) {
        for (int i = 0; i < 300 && !g_stop; i++)
            usleep(200 * 1000);
        if (g_stop)
            break;
        Db *db = db_acquire();
        long long last = 0;
        Prep *st = db_prep(db, "SELECT COALESCE(MAX(created_at),0) FROM backups WHERE kind='auto'");
        if (st && db_step(st) == SQLITE_ROW)
            last = db_col_int(st, 0);
        db_finalize(st);
        db_release(db);
        if (now_s() - last < BACKUP_INTERVAL)
            continue;
        char *name = NULL, *err = NULL;
        if (backup_run("auto", &name, &err) == 0) {
            free(name);
        } else {
            log_error("automatic backup failed: %s", err ? err : "unknown");
            Db *d2 = db_acquire();
            event_record(d2, "error", "backup", "自动备份失败", err);
            db_release(d2);
            free(err);
        }
    }
    return NULL;
}

void backup_init(void)
{
    mkdir_p(g_cfg.backup_dir, 0700);
    if (pthread_create(&g_thread, NULL, backup_main, NULL) != 0)
        log_warn("cannot start backup scheduler");
}

void backup_shutdown(void)
{
    g_stop = 1;
    pthread_join(g_thread, NULL);
}

/* ------------------------------------------------------------------ */
/* handlers                                                            */
/* ------------------------------------------------------------------ */
static void h_backup_list(HttpReq *r, HttpRes *res)
{
    if (!auth_require_admin(r, res))
        return;
    Prep *st = db_prep(r->db,
                       "SELECT id,filename,size,sha256,kind,status,created_at FROM backups"
                       " ORDER BY id DESC LIMIT 100");
    Sb b;
    sb_init(&b);
    sb_append(&b, "{\"items\":[");
    int first = 1;
    while (st && db_step(st) == SQLITE_ROW) {
        if (!first)
            sb_putc(&b, ',');
        first = 0;
        sb_appendf(&b, "{\"id\":%lld,\"filename\":", db_col_int(st, 0));
        sb_json_str(&b, db_col_text(st, 1));
        sb_appendf(&b, ",\"size\":%lld,\"sha256\":", db_col_int(st, 2));
        sb_json_str(&b, db_col_text(st, 3));
        sb_append(&b, ",\"kind\":");
        sb_json_str(&b, db_col_text(st, 4));
        sb_append(&b, ",\"status\":");
        sb_json_str(&b, db_col_text(st, 5));
        sb_appendf(&b, ",\"created_at\":%lld}", db_col_int(st, 6));
    }
    db_finalize(st);
    sb_appendf(&b, "],\"policy\":{\"interval_days\":7,\"keep\":%d,\"auto_enabled\":true}}",
               g_cfg.backup_keep > 0 ? g_cfg.backup_keep : BACKUP_KEEP_DEFAULT);
    res_ok_json(res, b.p);
    sb_free(&b);
}

static void h_backup_create(HttpReq *r, HttpRes *res)
{
    if (!auth_require_admin(r, res))
        return;
    if (!rate_allow("backup", r->ip, 6, 60)) {
        res_error(res, 429, "rate_limited", "操作过于频繁，请稍后再试");
        return;
    }
    char *name = NULL, *err = NULL;
    if (backup_run("manual", &name, &err) != 0) {
        Db *db = r->db;
        event_record(db, "error", "backup", "手动备份失败", err);
        res_error(res, 500, "backup_failed", err ? err : "备份失败");
        free(err);
        return;
    }
    audit_log(r, "backup_create", "backup", 0, "{\"kind\":\"manual\"}");
    Sb b;
    sb_init(&b);
    sb_append(&b, "{\"filename\":");
    sb_json_str(&b, name);
    sb_append(&b, "}");
    res_ok_json(res, b.p);
    sb_free(&b);
    free(name);
}

static void h_backup_download(HttpReq *r, HttpRes *res)
{
    if (!auth_require_admin(r, res))
        return;
    long long id = 0;
    str_to_ll(r->params[0], &id);
    Prep *st = db_prep(r->db, "SELECT filename,path FROM backups WHERE id=?");
    db_bind_int(st, 1, id);
    if (!st || db_step(st) != SQLITE_ROW) {
        db_finalize(st);
        res_error(res, 404, "not_found", "备份不存在");
        return;
    }
    char *fname = xstrdup(db_col_text(st, 0) ? db_col_text(st, 0) : "backup.db");
    char *path = xstrdup(db_col_text(st, 1) ? db_col_text(st, 1) : "");
    db_finalize(st);
    /* path must stay inside the configured backup directory */
    if (!str_has_prefix(path, g_cfg.backup_dir) || strstr(path, "..")) {
        free(fname);
        free(path);
        res_error(res, 400, "invalid_path", "备份路径无效");
        return;
    }
    if (!file_exists(path)) {
        free(fname);
        free(path);
        res_error(res, 404, "not_found", "备份文件不存在");
        return;
    }
    char *hdr = xasprintf("Content-Disposition: attachment; filename=\"%s\"", fname);
    res_add_header(res, hdr);
    res_add_header(res, "Cache-Control: no-store");
    res_add_header(res, "Content-Type: application/octet-stream");
    free(hdr);
    res_file(res, path, "application/octet-stream");
    audit_log(r, "backup_download", "backup", id, "{}");
    free(fname);
    free(path);
}

static void h_backup_delete(HttpReq *r, HttpRes *res)
{
    if (!auth_require_admin(r, res))
        return;
    long long id = 0;
    str_to_ll(r->params[0], &id);
    Json *j = req_json(r);
    if (!j || !jbool(j, "confirm", 0)) {
        json_free(j);
        res_error(res, 400, "confirm_required", "删除备份需要确认操作");
        return;
    }
    json_free(j);
    Prep *st = db_prep(r->db, "SELECT path FROM backups WHERE id=?");
    db_bind_int(st, 1, id);
    char *path = NULL;
    if (st && db_step(st) == SQLITE_ROW && db_col_text(st, 0))
        path = xstrdup(db_col_text(st, 0));
    db_finalize(st);
    if (path && str_has_prefix(path, g_cfg.backup_dir) && !strstr(path, ".."))
        file_remove(path);
    free(path);
    Prep *del = db_prep(r->db, "DELETE FROM backups WHERE id=?");
    db_bind_int(del, 1, id);
    db_done(del);
    db_finalize(del);
    audit_log(r, "backup_delete", "backup", id, "{}");
    res_ok_json(res, "{}");
}

void backup_register_routes(Router *rt)
{
    router_add(rt, "GET", "/api/admin/backups", h_backup_list);
    router_add(rt, "POST", "/api/admin/backups", h_backup_create);
    router_add(rt, "GET", "/api/admin/backups/:id/download", h_backup_download);
    router_add(rt, "DELETE", "/api/admin/backups/:id", h_backup_delete);
}
