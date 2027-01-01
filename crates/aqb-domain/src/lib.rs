//! Domain layer. No SQLx, HTTP or desktop framework dependencies live here.

pub mod backups;
pub mod jobs;
pub mod settings;

pub use backups::{BackupRecord, BackupStatus, BackupType, NewBackupRecord};
pub use jobs::{Job, JobKind, JobStatus, NewJob};
pub use settings::AppSetting;
