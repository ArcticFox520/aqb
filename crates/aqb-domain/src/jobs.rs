use serde_json::Value;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize, utoipa::ToSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    DocumentParse,
    Ocr,
    KnowledgeExtraction,
    QuestionGeneration,
    QuestionImport,
    QuestionExport,
    TextGrading,
    ImageRecognition,
    ImageGrading,
    Backup,
    StatsRebuild,
}

impl JobKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DocumentParse => "document_parse",
            Self::Ocr => "ocr",
            Self::KnowledgeExtraction => "knowledge_extraction",
            Self::QuestionGeneration => "question_generation",
            Self::QuestionImport => "question_import",
            Self::QuestionExport => "question_export",
            Self::TextGrading => "text_grading",
            Self::ImageRecognition => "image_recognition",
            Self::ImageGrading => "image_grading",
            Self::Backup => "backup",
            Self::StatsRebuild => "stats_rebuild",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "document_parse" => Some(Self::DocumentParse),
            "ocr" => Some(Self::Ocr),
            "knowledge_extraction" => Some(Self::KnowledgeExtraction),
            "question_generation" => Some(Self::QuestionGeneration),
            "question_import" => Some(Self::QuestionImport),
            "question_export" => Some(Self::QuestionExport),
            "text_grading" => Some(Self::TextGrading),
            "image_recognition" => Some(Self::ImageRecognition),
            "image_grading" => Some(Self::ImageGrading),
            "backup" => Some(Self::Backup),
            "stats_rebuild" => Some(Self::StatsRebuild),
            _ => None,
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize, utoipa::ToSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum JobLogLevel {
    Debug,
    Info,
    Warning,
    Error,
}

impl JobLogLevel {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Debug => "debug",
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "debug" => Some(Self::Debug),
            "info" => Some(Self::Info),
            "warning" => Some(Self::Warning),
            "error" => Some(Self::Error),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct JobLog {
    pub id: String,
    pub job_id: String,
    pub level: JobLogLevel,
    pub message: String,
    pub details: Option<Value>,
    pub created_at: i64,
}

/// Durable job event written in the same transaction as the job mutation.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, utoipa::ToSchema)]
pub struct JobEvent {
    pub id: i64,
    pub job_id: String,
    pub event_type: String,
    pub payload: Value,
    pub created_at: i64,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, utoipa::ToSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Pending,
    Running,
    Succeeded,
    Partial,
    Failed,
    Cancelled,
}

impl JobStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Partial => "partial",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "running" => Some(Self::Running),
            "succeeded" => Some(Self::Succeeded),
            "partial" => Some(Self::Partial),
            "failed" => Some(Self::Failed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }

    pub const fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Succeeded | Self::Partial | Self::Failed | Self::Cancelled
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewJob {
    pub kind: JobKind,
    pub payload: Value,
    pub priority: i32,
    pub max_attempts: i32,
    pub timeout_seconds: Option<i32>,
    pub related_entity_type: Option<String>,
    pub related_entity_id: Option<String>,
}

impl NewJob {
    pub fn new(kind: JobKind, payload: Value) -> Self {
        Self {
            kind,
            payload,
            priority: 0,
            max_attempts: 3,
            timeout_seconds: None,
            related_entity_type: None,
            related_entity_id: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Job {
    pub id: String,
    pub kind: JobKind,
    pub status: JobStatus,
    pub priority: i32,
    pub payload: Value,
    pub result: Option<Value>,
    pub progress: i32,
    pub attempt: i32,
    pub max_attempts: i32,
    pub retry_of_job_id: Option<String>,
    pub cancel_requested: bool,
    pub timeout_seconds: Option<i32>,
    pub related_entity_type: Option<String>,
    pub related_entity_id: Option<String>,
    pub worker_id: Option<String>,
    pub lease_expires_at: Option<i64>,
    pub heartbeat_at: Option<i64>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
}
