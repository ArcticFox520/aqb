#include "qb.h"

#include <errno.h>
#include <signal.h>
#include <sys/stat.h>
#include <unistd.h>

Cfg g_cfg;

static int env_int(const char *name, int def)
{
    const char *v = getenv(name);
    if (!v || !*v)
        return def;
    int out = def;
    if (!str_to_int(v, &out))
        return def;
    return out;
}

static long long env_ll(const char *name, long long def)
{
    const char *v = getenv(name);
    if (!v || !*v)
        return def;
    long long out = def;
    if (!str_to_ll(v, &out))
        return def;
    return out;
}

void config_load(void)
{
    memset(&g_cfg, 0, sizeof(g_cfg));
    g_cfg.port = env_int("QB_PORT", 8080);
    if (g_cfg.port <= 0 || g_cfg.port > 65535)
        g_cfg.port = 8080;
    const char *env;
    env = getenv("QB_DATA_DIR");
    g_cfg.data_dir = xstrdup(env && *env ? env : "data");
    env = getenv("QB_DB_PATH");
    g_cfg.db_path = env && *env ? xstrdup(env) : path_join(g_cfg.data_dir, "qbank.db");
    env = getenv("QB_WEB_DIR");
    g_cfg.web_dir = xstrdup(env && *env ? env : "web");
    env = getenv("QB_BACKUP_DIR");
    g_cfg.backup_dir = env && *env ? xstrdup(env) : path_join(g_cfg.data_dir, "backups");
    env = getenv("QB_UPLOAD_DIR");
    g_cfg.upload_dir = env && *env ? xstrdup(env) : path_join(g_cfg.data_dir, "uploads");
    g_cfg.cookie_secure = env_int("QB_COOKIE_SECURE", 0);
    g_cfg.session_ttl = env_ll("QB_SESSION_TTL_HOURS", 168) * 3600;
    g_cfg.max_upload = (size_t)env_ll("QB_MAX_UPLOAD_BYTES", 1024 * 1024);
    g_cfg.ai_timeout = env_int("QB_AI_TIMEOUT", 60);
    if (g_cfg.ai_timeout < 5)
        g_cfg.ai_timeout = 5;
    if (g_cfg.ai_timeout > 300)
        g_cfg.ai_timeout = 300;
    g_cfg.workers = env_int("QB_WORKERS", 2);
    g_cfg.backup_keep = env_int("QB_BACKUP_KEEP", 4);
    g_cfg.allow_private_ai = env_int("QB_AI_ALLOW_PRIVATE", 0);
    env = getenv("QB_AI_PORTS");
    g_cfg.ai_ports = xstrdup(env && *env ? env : "443,8443");
    env = getenv("QB_ADMIN_USER");
    g_cfg.admin_user = xstrdup(env && *env ? env : "admin");
    env = getenv("QB_ADMIN_PASSWORD");
    g_cfg.admin_pass = xstrdup(env ? env : "");
}

static void h_health(HttpReq *r, HttpRes *res)
{
    (void)r;
    Sb b;
    sb_init(&b);
    sb_appendf(&b, "{\"status\":\"ok\",\"version\":\"" QB_VERSION "\",\"time\":%lld}", now_s());
    res_ok_json(res, b.p);
    sb_free(&b);
}

static void register_routes(Router *rt)
{
    router_add(rt, "GET", "/api/health", h_health);
    auth_register_routes(rt);
    banks_register_routes(rt);
    practice_register_routes(rt);
    wrongbook_register_routes(rt);
    exams_register_routes(rt);
    ai_register_routes(rt);
    aigen_register_routes(rt);
    appeals_register_routes(rt);
    stats_register_routes(rt);
    admin_register_routes(rt);
    backup_register_routes(rt);
}

static volatile sig_atomic_t g_shutdown;

static void on_signal(int sig)
{
    (void)sig;
    g_shutdown = 1;
    http_server_stop();
}

static int cmd_serve(void)
{
    if (mkdir_p(g_cfg.data_dir, 0750) != 0)
        die("cannot create data dir %s", g_cfg.data_dir);
    mkdir_p(g_cfg.backup_dir, 0700);
    mkdir_p(g_cfg.upload_dir, 0700);
    db_init(g_cfg.db_path, 8);
    db_migrate();
    seed_admin();
    crypto_init();

    Router rt = {0};
    register_routes(&rt);

    signal(SIGPIPE, SIG_IGN);
    struct sigaction sa;
    memset(&sa, 0, sizeof(sa));
    sa.sa_handler = on_signal;
    sigaction(SIGINT, &sa, NULL);
    sigaction(SIGTERM, &sa, NULL);

    auth_start_cleanup();
    tasks_init();
    exams_start_sweeper();
    backup_init();

    if (g_cfg.allow_private_ai)
        log_warn("QB_AI_ALLOW_PRIVATE is enabled - AI SSRF protection is relaxed, NEVER use in production");
    log_info("qbank " QB_VERSION " starting (data=%s db=%s web=%s)", g_cfg.data_dir,
             g_cfg.db_path, g_cfg.web_dir);
    http_server_run(&rt);

    log_info("shutting down");
    backup_shutdown();
    exams_stop_sweeper();
    tasks_shutdown();
    auth_stop_cleanup();
    db_shutdown();
    (void)g_shutdown;
    return 0;
}

static int cmd_backup_now(void)
{
    if (mkdir_p(g_cfg.data_dir, 0750) != 0)
        die("cannot create data dir");
    db_init(g_cfg.db_path, 2);
    db_migrate();
    char *name = NULL, *err = NULL;
    if (backup_run("manual", &name, &err) != 0) {
        fprintf(stderr, "backup failed: %s\n", err ? err : "unknown");
        free(err);
        db_shutdown();
        return 1;
    }
    printf("backup created: %s\n", name);
    free(name);
    db_shutdown();
    return 0;
}

int main(int argc, char **argv)
{
    const char *cmd = argc > 1 ? argv[1] : "serve";
    config_load();

    if (strcmp(cmd, "version") == 0 || strcmp(cmd, "--version") == 0) {
        printf("qbank " QB_VERSION "\n");
        return 0;
    }
    if (strcmp(cmd, "hash-password") == 0) {
        if (argc < 3) {
            fprintf(stderr, "usage: %s hash-password <password>\n", argv[0]);
            return 2;
        }
        char *h = auth_hash_password(argv[2]);
        printf("%s\n", h);
        free(h);
        return 0;
    }
    if (strcmp(cmd, "migrate") == 0) {
        if (mkdir_p(g_cfg.data_dir, 0750) != 0)
            die("cannot create data dir");
        db_init(g_cfg.db_path, 2);
        db_migrate();
        db_shutdown();
        printf("migrations applied\n");
        return 0;
    }
    if (strcmp(cmd, "backup") == 0)
        return cmd_backup_now();
    if (strcmp(cmd, "serve") == 0)
        return cmd_serve();
    fprintf(stderr,
            "usage: %s <serve|backup|migrate|hash-password|version>\n", argv[0]);
    return 2;
}
