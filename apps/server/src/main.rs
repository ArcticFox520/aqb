use std::path::PathBuf;

use aqb_api::router;
use aqb_infrastructure::bootstrap::{build_application, AppRuntime};
use aqb_infrastructure::{DataPaths, Database, ServerConfig};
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
    let address = config.socket_addr()?;

    let runtime = initialize_runtime(&config).await?;
    let application = runtime.application.clone();
    let worker = runtime.worker.clone();
    tokio::spawn(async move {
        worker.run().await;
    });
    let sweeper = runtime.sweeper.clone();
    tokio::spawn(async move {
        sweeper.run().await;
    });
    let app = router(application);
    let listener = TcpListener::bind(address).await?;
    let database_path = DataPaths::new(&config.data_dir).database_path();
    info!(
        %address,
        data_dir = %config.data_dir.display(),
        database = %database_path.display(),
        "AQB Next server started"
    );

    if let Err(error) = axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
    {
        error!(%error, "server stopped with an error");
        return Err(error.into());
    }
    info!("AQB Next server stopped");
    Ok(())
}

async fn initialize_runtime(config: &ServerConfig) -> anyhow::Result<AppRuntime> {
    let paths = DataPaths::new(&config.data_dir);
    paths.ensure()?;
    let database = Database::connect(&paths.database_path()).await?;
    database.migrate().await?;
    Ok(build_application(paths, database).await?)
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
    use aqb_common::HealthStatus;
    use aqb_infrastructure::ServerConfig;
    use clap::Parser;

    use super::{initialize_runtime, Args};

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
