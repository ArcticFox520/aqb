//! Infrastructure adapters: configuration, persistence, files and secrets.

use std::fmt;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;

use aqb_security::{
    validate_allowed_origins, validate_token, BindPolicy, CidrError, CidrSet, OriginError,
    DEFAULT_LAN_CIDRS,
};
use directories::BaseDirs;
use thiserror::Error;

pub mod ai;
pub mod backup;
pub mod bootstrap;
pub mod content;
pub mod database;
pub mod document;
pub mod engines;
pub mod files;
pub mod generation;
pub mod learning;
pub mod paths;
pub mod portable;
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
    #[error("invalid boolean configuration for {0}: {1}")]
    InvalidBoolean(String, String),
    #[error("invalid LAN token configuration")]
    InvalidLanToken,
    #[error("invalid allowed origin: {0}")]
    InvalidOrigin(#[from] OriginError),
    #[error("invalid LAN CIDR: {0}")]
    InvalidCidr(#[from] CidrError),
    #[error("invalid AQB_NEXT_RATE_LIMIT_PER_MINUTE: {0}")]
    InvalidRateLimit(String),
    #[error("invalid AQB_NEXT_WEB_DIR: {0}")]
    InvalidWebDir(String),
}

/// Server configuration using the new `AQB_NEXT_*` namespace only.
#[derive(Clone, PartialEq, Eq)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub data_dir: PathBuf,
    pub lan_enabled: bool,
    pub lan_token: Option<String>,
    pub allowed_origins: Vec<String>,
    pub lan_cidrs: Vec<String>,
    pub rate_limit_per_minute: u32,
    pub web_dir: Option<PathBuf>,
}

impl fmt::Debug for ServerConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ServerConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("data_dir", &self.data_dir)
            .field("lan_enabled", &self.lan_enabled)
            .field("lan_token", &self.lan_token.as_ref().map(|_| "<redacted>"))
            .field("allowed_origins", &self.allowed_origins)
            .field("lan_cidrs", &self.lan_cidrs)
            .field("rate_limit_per_minute", &self.rate_limit_per_minute)
            .field("web_dir", &self.web_dir)
            .finish()
    }
}

impl Default for ServerConfig {
    fn default() -> Self {
        let system_default = BaseDirs::new()
            .map(|dirs| dirs.data_dir().join("aqb-next"))
            .unwrap_or_else(|| PathBuf::from("aqb-next"));
        let data_dir = portable::server_data_root(system_default);
        let lan_cidrs = DEFAULT_LAN_CIDRS
            .iter()
            .map(|value| (*value).to_owned())
            .collect();
        Self {
            host: "127.0.0.1".to_owned(),
            port: 8787,
            data_dir,
            lan_enabled: false,
            lan_token: None,
            allowed_origins: Vec::new(),
            lan_cidrs,
            rate_limit_per_minute: 300,
            web_dir: None,
        }
    }
}

fn parse_bool(name: &str, raw: &str) -> Result<bool, ConfigError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        _ => Err(ConfigError::InvalidBoolean(name.to_owned(), raw.to_owned())),
    }
}

fn split_list(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .collect()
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
        let env_data_dir = lookup("AQB_NEXT_DATA_DIR")
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .map(PathBuf::from);
        let data_dir = portable::resolve_server_data_root(
            defaults.data_dir,
            env_data_dir,
            portable::executable_dir().as_deref(),
        );
        let lan_enabled = match lookup("AQB_NEXT_LAN_ENABLED") {
            Some(raw) => parse_bool("AQB_NEXT_LAN_ENABLED", &raw)?,
            None => defaults.lan_enabled,
        };
        let lan_token = lookup("AQB_NEXT_LAN_TOKEN")
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        if let Some(token) = lan_token.as_deref() {
            if !validate_token(token) {
                return Err(ConfigError::InvalidLanToken);
            }
        }
        let allowed_origins = match lookup("AQB_NEXT_ALLOWED_ORIGINS") {
            Some(raw) => validate_allowed_origins(&split_list(&raw))?,
            None => Vec::new(),
        };
        let lan_cidrs = match lookup("AQB_NEXT_LAN_CIDRS") {
            Some(raw) if !raw.trim().is_empty() => split_list(&raw),
            _ => defaults.lan_cidrs,
        };
        CidrSet::parse(&lan_cidrs)?;
        let rate_limit_per_minute = match lookup("AQB_NEXT_RATE_LIMIT_PER_MINUTE") {
            Some(raw) => raw
                .trim()
                .parse::<u32>()
                .map_err(|_| ConfigError::InvalidRateLimit(raw))?,
            None => defaults.rate_limit_per_minute,
        };
        let web_dir = lookup("AQB_NEXT_WEB_DIR")
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .map(PathBuf::from);
        if let Some(directory) = web_dir.as_deref() {
            if !directory.is_dir() {
                return Err(ConfigError::InvalidWebDir(
                    directory.to_string_lossy().to_string(),
                ));
            }
        }
        let config = Self {
            host,
            port,
            data_dir,
            lan_enabled,
            lan_token,
            allowed_origins,
            lan_cidrs,
            rate_limit_per_minute,
            web_dir,
        };
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<IpAddr, ConfigError> {
        let address = BindPolicy::with_lan(self.lan_enabled).validate(&self.host)?;
        if let Some(token) = self.lan_token.as_deref() {
            if !validate_token(token.trim()) {
                return Err(ConfigError::InvalidLanToken);
            }
        }
        validate_allowed_origins(&self.allowed_origins)?;
        if !self.lan_cidrs.is_empty() {
            CidrSet::parse(&self.lan_cidrs)?;
        }
        if let Some(directory) = self.web_dir.as_deref() {
            if !directory.is_dir() {
                return Err(ConfigError::InvalidWebDir(
                    directory.to_string_lossy().to_string(),
                ));
            }
        }
        Ok(address)
    }

    pub fn socket_addr(&self) -> Result<SocketAddr, ConfigError> {
        Ok(SocketAddr::new(self.validate()?, self.port))
    }
}
