use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use aqb_api::router_with_security_and_shutdown;
use aqb_api::security::{LanSecurity, LanSecurityConfig};
use aqb_infrastructure::bootstrap::{bootstrap_runtime_with_runtime_info, AppRuntime};
use aqb_infrastructure::{DataPaths, ServerConfig};
use aqb_security::{is_loopback, token_filename};
use clap::Parser;
use tokio::net::TcpListener;
use tracing::{error, info};
use tracing_subscriber::EnvFilter;

/// Run the AQB Next server.
#[derive(Debug, Parser)]
#[command(name = "aqb-server", version, about = "AQB Next server")]
struct Args {
    /// Loopback IP address to bind (non-loopback is rejected until LAN pairing exists).
    #[arg(long)]
    host: Option<String>,
    /// TCP port to listen on.
    #[arg(long, value_parser = clap::value_parser!(u16).range(1..))]
    port: Option<u16>,
    /// New-instance data directory (never the legacy AQB data directory).
    #[arg(long)]
    data_dir: Option<PathBuf>,
    /// Explicitly enable LAN access (requires a bearer token).
    #[arg(long)]
    lan: bool,
    /// Explicit LAN bearer token (prefer AQB_NEXT_LAN_TOKEN in long-lived shells).
    #[arg(long)]
    lan_token: Option<String>,
    /// Additional allowed CORS origin (repeatable or comma separated).
    #[arg(long = "allowed-origin")]
    allowed_origins: Vec<String>,
    /// LAN CIDR allowlist entries (repeatable or comma separated).
    #[arg(long = "lan-cidr")]
    lan_cidrs: Vec<String>,
    /// Per-peer requests per minute limit (0 disables).
    #[arg(long)]
    rate_limit: Option<u32>,
    /// Directory containing the built Web assets for static SPA serving.
    #[arg(long)]
    web_dir: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    initialize_logging();

    let mut config = ServerConfig::from_env()?;
    if let Some(host) = args.host {
        config.host = host;
    }
    if let Some(port) = args.port {
        config.port = port;
    }
    if let Some(data_dir) = args.data_dir {
        config.data_dir = data_dir;
    }
    if args.lan {
        config.lan_enabled = true;
    }
    if let Some(token) = args.lan_token {
        let token = token.trim().to_owned();
        if token.is_empty() {
            anyhow::bail!("LAN token must not be empty");
        }
        config.lan_token = Some(token);
    }
    if !args.allowed_origins.is_empty() {
        config.allowed_origins = split_cli_list(&args.allowed_origins);
    }
    if !args.lan_cidrs.is_empty() {
        config.lan_cidrs = split_cli_list(&args.lan_cidrs);
    }
    if let Some(rate_limit) = args.rate_limit {
        config.rate_limit_per_minute = rate_limit;
    }
    if let Some(web_dir) = args.web_dir {
        config.web_dir = Some(web_dir);
    }
    let address = config.socket_addr()?;
    let paths = DataPaths::new(&config.data_dir);
    paths.ensure()?;
    // Acquire the data-root instance lock (via runtime bootstrap) before
    // loading/creating the LAN token so a second process cannot race token
    // creation or pending restore completion.
    let runtime = initialize_runtime(&config).await?;
    let security = initialize_security(&config, &paths)?;
    if !is_loopback(address.ip()) && !security.token_configured() {
        anyhow::bail!("LAN binding requires a configured bearer token");
    }
    security.record(
        "lan_started",
        None,
        None,
        None,
        None,
        Some(if config.lan_enabled {
            "lan"
        } else {
            "loopback"
        }),
    );

    let application = runtime.application.clone();
    let shutdown_application = application.clone();
    let worker = runtime.worker.clone();
    let worker_shutdown = runtime.shutdown_receiver();
    let worker_task = tokio::spawn(async move {
        worker.run_with_shutdown(worker_shutdown).await;
    });
    let sweeper = runtime.sweeper.clone();
    let sweeper_shutdown = runtime.shutdown_receiver();
    let sweeper_task = tokio::spawn(async move {
        sweeper.run_with_shutdown(sweeper_shutdown).await;
    });
    let scheduler = runtime.backup_scheduler.as_ref().clone();
    let scheduler_shutdown = runtime.shutdown_receiver();
    let scheduler_task = tokio::spawn(async move {
        scheduler.run_with_shutdown(scheduler_shutdown).await;
    });
    let app = router_with_security_and_shutdown(
        application,
        security,
        config.web_dir.clone(),
        runtime.shutdown_sender(),
    );
    let listener = TcpListener::bind(address).await?;
    info!(%address, "AQB Next server started");

    let shutdown_sender = runtime.shutdown_sender();
    let serve_result = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        tokio::select! {
            _ = shutdown_signal() => {}
            _ = shutdown_application.wait_for_shutdown() => {}
        }
        let _ = shutdown_sender.send(true);
    })
    .await;

    // Ensure background tasks stop even when `serve` failed before a signal
    // was delivered, then wait for in-flight work and close SQLite cleanly.
    runtime.signal_shutdown();
    for task in [worker_task, sweeper_task, scheduler_task] {
        if let Err(error) = task.await {
            error!(%error, "background task terminated abnormally");
        }
    }
    runtime.database.pool().close().await;

    if let Err(error) = serve_result {
        error!(%error, "server stopped with an error");
        return Err(error.into());
    }
    info!("AQB Next server stopped");
    Ok(())
}

fn split_cli_list(values: &[String]) -> Vec<String> {
    values
        .iter()
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .collect()
}

fn initialize_security(
    config: &ServerConfig,
    paths: &DataPaths,
) -> anyhow::Result<Arc<LanSecurity>> {
    let token_path = if config.lan_enabled && config.lan_token.is_none() {
        Some(paths.secrets_dir().join(token_filename()))
    } else {
        None
    };
    let security = LanSecurity::new(
        LanSecurityConfig {
            lan_enabled: config.lan_enabled,
            token: config.lan_token.clone(),
            allowed_origins: config.allowed_origins.clone(),
            lan_cidrs: config.lan_cidrs.clone(),
            rate_limit_per_minute: config.rate_limit_per_minute,
        },
        token_path,
        Some(paths.security_log_path()),
    )?;
    Ok(Arc::new(security))
}

async fn initialize_runtime(config: &ServerConfig) -> anyhow::Result<AppRuntime> {
    let paths = DataPaths::new(&config.data_dir);
    let security_mode = if config.lan_enabled {
        "lan"
    } else {
        "loopback"
    };
    Ok(bootstrap_runtime_with_runtime_info(paths, "server", security_mode).await?)
}

fn initialize_logging() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("aqb_server=info,aqb_api=info,tower_http=info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(true)
        .init();
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    {
        let terminate = async {
            if let Ok(mut signal) =
                tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            {
                signal.recv().await;
            }
        };
        tokio::select! {
            _ = ctrl_c => {}
            _ = terminate => {}
        }
    }

    #[cfg(not(unix))]
    {
        ctrl_c.await;
    }
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;
    use std::sync::atomic::Ordering;
    use std::sync::Arc;
    use std::time::Duration;

    use aqb_api::router_with_security_and_shutdown;
    use aqb_api::security::LanSecurity;
    use aqb_application::repositories::JobRepository;
    use aqb_common::HealthStatus;
    use aqb_domain::{JobKind, JobStatus, NewJob};
    use aqb_infrastructure::backup::{BackupError, BackupOptions};
    use aqb_infrastructure::repositories::SqliteJobRepository;
    use aqb_infrastructure::{DataPaths, ServerConfig};
    use clap::Parser;
    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;

    use super::{initialize_runtime, initialize_security, Args};

    #[test]
    fn cli_defaults_do_not_override_the_safe_configuration() {
        let args = Args::try_parse_from(["aqb-server"]).expect("defaults must parse");

        assert!(args.host.is_none());
        assert!(args.port.is_none());
        assert!(args.data_dir.is_none());
    }

    #[test]
    fn cli_rejects_port_zero() {
        assert!(Args::try_parse_from(["aqb-server", "--port", "0"]).is_err());
    }

    #[test]
    fn security_setup_generates_a_private_lan_token_when_lan_is_enabled() {
        let temp = tempfile::tempdir().expect("tempdir");
        let config = ServerConfig {
            data_dir: temp.path().join("aqb-next"),
            lan_enabled: true,
            ..ServerConfig::default()
        };
        let paths = DataPaths::new(&config.data_dir);
        paths.ensure().expect("paths");
        let security = super::initialize_security(&config, &paths).expect("security");
        assert!(security.lan_enabled());
        assert!(security.token_configured());
        let token_path = paths.secrets_dir().join("lan.token");
        assert!(token_path.is_file());
        let token = aqb_security::load_token(&token_path).expect("token");
        assert_eq!(security.token().as_deref(), Some(token.as_str()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&token_path)
                .expect("metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }
    }

    #[tokio::test]
    async fn runtime_settings_report_server_and_lan_mode() {
        let temp = tempfile::tempdir().expect("tempdir");
        let config = ServerConfig {
            data_dir: temp.path().join("aqb-next-lan"),
            lan_enabled: true,
            ..ServerConfig::default()
        };
        let runtime = initialize_runtime(&config).await.expect("runtime");
        let settings = runtime
            .application
            .settings()
            .expect("settings")
            .list()
            .await
            .expect("settings view");
        assert_eq!(settings.read_only.entry_mode, "server");
        assert_eq!(settings.read_only.security_mode, "lan");
    }

    #[tokio::test]
    async fn active_sse_connection_does_not_block_graceful_shutdown() {
        let temp = tempfile::tempdir().expect("tempdir");
        let config = ServerConfig {
            data_dir: temp.path().join("aqb-next-sse-shutdown"),
            ..ServerConfig::default()
        };
        let runtime = initialize_runtime(&config).await.expect("runtime");
        let jobs = SqliteJobRepository::new(runtime.database.clone());
        let job = jobs
            .enqueue(&NewJob::new(JobKind::Backup, json!({})))
            .await
            .expect("enqueue");
        let app = router_with_security_and_shutdown(
            runtime.application.clone(),
            Arc::new(LanSecurity::local_default()),
            None,
            runtime.shutdown_sender(),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("address");
        let shutdown_application = runtime.application.clone();
        let shutdown_sender = runtime.shutdown_sender();
        let serve = tokio::spawn(async move {
            axum::serve(
                listener,
                app.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .with_graceful_shutdown(async move {
                shutdown_application.wait_for_shutdown().await;
                let _ = shutdown_sender.send(true);
            })
            .await
            .expect("serve");
        });
        let mut stream = TcpStream::connect(address).await.expect("connect");
        let request = format!(
            "GET /api/v1/jobs/{}/events HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: keep-alive\r\n\r\n",
            job.id
        );
        stream
            .write_all(request.as_bytes())
            .await
            .expect("write request");
        let mut buffer = Vec::new();
        let mut chunk = [0u8; 1024];
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                let read = stream.read(&mut chunk).await.expect("read response");
                assert!(read > 0, "connection closed before snapshot");
                buffer.extend_from_slice(&chunk[..read]);
                if String::from_utf8_lossy(&buffer).contains("event: snapshot") {
                    break;
                }
            }
        })
        .await
        .expect("SSE snapshot before shutdown");
        runtime.application.request_shutdown();
        tokio::time::timeout(Duration::from_secs(3), serve)
            .await
            .expect("server stopped despite active SSE connection")
            .expect("serve task");
    }

    #[test]
    fn explicit_lan_token_is_fixed_and_does_not_create_a_token_file() {
        let token = aqb_security::generate_token().expect("token");
        let temp = tempfile::tempdir().expect("tempdir");
        let config = ServerConfig {
            data_dir: temp.path().join("aqb-next-explicit-token"),
            lan_enabled: true,
            lan_token: Some(token.clone()),
            ..ServerConfig::default()
        };
        let paths = DataPaths::new(&config.data_dir);
        paths.ensure().expect("paths");
        let security = initialize_security(&config, &paths).expect("security");
        assert!(security.token_configured());
        assert!(!security.token_rotatable());
        assert_eq!(security.token().as_deref(), Some(token.as_str()));
        assert!(!paths.secrets_dir().join("lan.token").exists());
    }

    #[tokio::test]
    async fn runtime_maintenance_gates_work_and_shutdown_stops_tasks_and_closes_pool() {
        let temp = tempfile::tempdir().expect("tempdir");
        let config = ServerConfig {
            data_dir: temp.path().join("aqb-next-shutdown"),
            ..ServerConfig::default()
        };
        let runtime = initialize_runtime(&config).await.expect("runtime");
        let jobs = SqliteJobRepository::new(runtime.database.clone());
        let job = jobs
            .enqueue(&NewJob::new(JobKind::Backup, json!({})))
            .await
            .expect("enqueue");
        runtime.maintenance_flag().store(true, Ordering::SeqCst);
        assert!(runtime.is_maintenance());
        assert!(runtime.application.is_maintenance());
        assert!(runtime.backups.is_maintenance());
        assert!(runtime.worker.run_once().await.expect("worker").is_none());
        assert_eq!(
            jobs.get(&job.id)
                .await
                .expect("job")
                .expect("present")
                .status,
            JobStatus::Pending
        );
        assert!(matches!(
            runtime.backups.create(BackupOptions::default()).await,
            Err(BackupError::Conflict(_))
        ));
        runtime.maintenance_flag().store(false, Ordering::SeqCst);

        let worker = runtime.worker.clone();
        let worker_shutdown = runtime.shutdown_receiver();
        let worker_task = tokio::spawn(async move {
            worker.run_with_shutdown(worker_shutdown).await;
        });
        let sweeper = runtime.sweeper.clone();
        let sweeper_shutdown = runtime.shutdown_receiver();
        let sweeper_task = tokio::spawn(async move {
            sweeper.run_with_shutdown(sweeper_shutdown).await;
        });
        let scheduler = runtime.backup_scheduler.as_ref().clone();
        let scheduler_shutdown = runtime.shutdown_receiver();
        let scheduler_task = tokio::spawn(async move {
            scheduler.run_with_shutdown(scheduler_shutdown).await;
        });
        runtime.signal_shutdown();
        tokio::time::timeout(Duration::from_secs(2), async {
            worker_task.await.expect("worker task");
            sweeper_task.await.expect("sweeper task");
            scheduler_task.await.expect("scheduler task");
        })
        .await
        .expect("background tasks stop after shutdown");
        runtime.database.pool().close().await;
        assert!(runtime.database.pool().is_closed());
    }

    #[tokio::test]
    async fn bootstrap_creates_the_new_database_under_configured_data_dir() {
        let temp = tempfile::tempdir().expect("tempdir");
        let config = ServerConfig {
            data_dir: temp.path().join("aqb-next"),
            ..ServerConfig::default()
        };

        let runtime = initialize_runtime(&config).await.expect("server bootstrap");
        let application = &runtime.application;

        assert!(config.data_dir.join("data").join("aqb.db").is_file());
        assert_eq!(application.health().await.status, HealthStatus::Ok);
        assert!(application.content().is_ok());
        assert!(application.documents().is_ok());
        assert!(application.ai().is_ok());
        assert!(application.generations().is_ok());
        assert!(application.jobs().is_ok());
        assert!(application.learning().is_ok());
        assert!(runtime.worker.run_once().await.expect("worker").is_none());
    }
}
