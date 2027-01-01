//! Domain layer. No SQLx, HTTP or desktop framework dependencies live here.

pub mod ai;
pub mod backups;
pub mod content;
pub mod document;
pub mod generation;
pub mod jobs;
pub mod learning;
pub mod settings;

pub use ai::*;
pub use backups::{BackupRecord, BackupStatus, BackupType, NewBackupRecord};
pub use content::*;
pub use document::*;
pub use generation::*;
pub use jobs::{Job, JobEvent, JobKind, JobLog, JobLogLevel, JobStatus, NewJob};
pub use learning::*;
pub use settings::AppSetting;
