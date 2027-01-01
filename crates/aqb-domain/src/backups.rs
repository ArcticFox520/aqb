#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupType {
    Manual,
    Auto,
    PreRestore,
}

impl BackupType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Auto => "auto",
            Self::PreRestore => "pre_restore",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "manual" => Some(Self::Manual),
            "auto" => Some(Self::Auto),
            "pre_restore" => Some(Self::PreRestore),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupStatus {
    Pending,
    Running,
    Succeeded,
    Failed,
    Deleted,
}

impl BackupStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Deleted => "deleted",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "running" => Some(Self::Running),
            "succeeded" => Some(Self::Succeeded),
            "failed" => Some(Self::Failed),
            "deleted" => Some(Self::Deleted),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewBackupRecord {
    pub id: Option<String>,
    pub filename: String,
    pub relative_path: String,
    pub format_version: i32,
    pub backup_type: BackupType,
    pub includes_uploads: bool,
    pub includes_documents: bool,
    pub job_id: Option<String>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BackupRecord {
    pub id: String,
    pub filename: String,
    pub relative_path: String,
    pub format_version: i32,
    pub size_bytes: Option<i64>,
    pub sha256: Option<String>,
    pub status: BackupStatus,
    pub backup_type: BackupType,
    pub includes_uploads: bool,
    pub includes_documents: bool,
    pub job_id: Option<String>,
    pub note: Option<String>,
    pub error_message: Option<String>,
    pub created_at: i64,
    pub completed_at: Option<i64>,
    pub deleted_at: Option<i64>,
    pub last_restored_at: Option<i64>,
    pub restore_count: i64,
}
