//! Infrastructure adapters: configuration, persistence, files and secrets.

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;

use aqb_security::BindPolicy;
use directories::BaseDirs;
use thiserror::Error;

pub mod ai;
pub mod backup;
pub mod bootstrap;
pub mod content;
pub mod database;
pub mod document;
pub mod files;
pub mod generation;
pub mod learning;
pub mod paths;
pub mod repositories;
pub mod restore;
pub mod runtime_lock;
pub mod secrets;

pub use ai::{SecretApiKeyStore, SqliteAiRepository};
pub use backup::{
    BackupError, BackupFileEntry, BackupManifest, BackupOptions, BackupScheduler, BackupService,
};
pub use database::{Database, StorageError};
pub use document::{FileDocumentFileStore, SqliteDocumentRepository};
pub use files::{FileStorage, FileStorageError, StorageArea, StoredFile};
pub use generation::SqliteGenerationRepository;
pub use learning::SqliteLearningRepository;
pub use paths::DataPaths;
pub use runtime_lock::{DataRootLock, MaintenanceLock};
pub use secrets::{SecretError, SecretStore};

/// Configuration errors for the server entrypoint.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ConfigError {
    #[error("invalid bind host: {0}")]
    InvalidHost(#[from] aqb_security::BindError),
    #[error("invalid AQB_NEXT_PORT: {0}")]
    InvalidPort(String),
}

/// Server configuration using the new `AQB_NEXT_*` namespace only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub data_dir: PathBuf,
}

impl Default for ServerConfig {
    fn default() -> Self {
        let data_dir = BaseDirs::new()
            .map(|dirs| dirs.data_dir().join("aqb-next"))
            .unwrap_or_else(|| PathBuf::from("aqb-next"));
        Self {
            host: "127.0.0.1".to_owned(),
            port: 8787,
            data_dir,
        }
    }
}

impl ServerConfig {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_source(|key| std::env::var(key).ok())
    }

    /// Build configuration from an injected source so tests never mutate process env.
    pub fn from_source<F>(lookup: F) -> Result<Self, ConfigError>
    where
        F: Fn(&str) -> Option<String>,
    {
        let defaults = Self::default();
        let host = lookup("AQB_NEXT_HOST").unwrap_or(defaults.host);
        let port = match lookup("AQB_NEXT_PORT") {
            Some(raw) => raw
                .parse::<u16>()
                .ok()
                .filter(|port| *port > 0)
                .ok_or(ConfigError::InvalidPort(raw))?,
            None => defaults.port,
        };
        let data_dir = lookup("AQB_NEXT_DATA_DIR")
            .filter(|value| !value.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or(defaults.data_dir);
        let config = Self {
            host,
            port,
            data_dir,
        };
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<IpAddr, ConfigError> {
        Ok(BindPolicy::default().validate(&self.host)?)
    }

    pub fn socket_addr(&self) -> Result<SocketAddr, ConfigError> {
        Ok(SocketAddr::new(self.validate()?, self.port))
    }
}
