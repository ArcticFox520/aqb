//! New-instance data directory layout. Legacy AQB data is never addressed here.

use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataPaths {
    root: PathBuf,
}

impl DataPaths {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn config_dir(&self) -> PathBuf {
        self.root.join("config")
    }

    pub fn data_dir(&self) -> PathBuf {
        self.root.join("data")
    }

    pub fn database_path(&self) -> PathBuf {
        self.data_dir().join("aqb.db")
    }

    pub fn instance_lock_path(&self) -> PathBuf {
        self.data_dir().join(".instance.lock")
    }

    pub fn maintenance_lock_path(&self) -> PathBuf {
        self.data_dir().join(".maintenance.lock")
    }

    pub fn uploads_dir(&self) -> PathBuf {
        self.data_dir().join("uploads")
    }

    pub fn documents_dir(&self) -> PathBuf {
        self.data_dir().join("documents")
    }

    pub fn pages_dir(&self) -> PathBuf {
        self.data_dir().join("pages")
    }

    pub fn answers_dir(&self) -> PathBuf {
        self.data_dir().join("answers")
    }

    pub fn exports_dir(&self) -> PathBuf {
        self.data_dir().join("exports")
    }

    pub fn imports_dir(&self) -> PathBuf {
        self.data_dir().join("imports")
    }

    pub fn restore_staging_dir(&self) -> PathBuf {
        self.data_dir().join(".restore-staging")
    }

    pub fn restore_journal_path(&self) -> PathBuf {
        self.data_dir().join(".restore-journal.json")
    }

    pub fn restore_history_path(&self) -> PathBuf {
        self.logs_dir().join("restore.jsonl")
    }

    pub fn security_log_path(&self) -> PathBuf {
        self.logs_dir().join("security.jsonl")
    }

    pub fn backups_dir(&self) -> PathBuf {
        self.data_dir().join("backups")
    }

    pub fn indexes_dir(&self) -> PathBuf {
        self.data_dir().join("indexes")
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.root.join("logs")
    }

    pub fn secrets_dir(&self) -> PathBuf {
        self.root.join("secrets")
    }

    pub fn master_key_path(&self) -> PathBuf {
        self.secrets_dir().join("master.key")
    }

    pub fn ensure(&self) -> io::Result<()> {
        for directory in [
            self.config_dir(),
            self.data_dir(),
            self.uploads_dir(),
            self.documents_dir(),
            self.pages_dir(),
            self.answers_dir(),
            self.exports_dir(),
            self.imports_dir(),
            self.backups_dir(),
            self.indexes_dir(),
            self.logs_dir(),
            self.secrets_dir(),
        ] {
            std::fs::create_dir_all(directory)?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(self.secrets_dir(), std::fs::Permissions::from_mode(0o700))?;
        }
        Ok(())
    }
}
