use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum KnowledgeOrigin {
    Manual,
    Ai,
    Import,
}

impl KnowledgeOrigin {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Ai => "ai",
            Self::Import => "import",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "manual" => Some(Self::Manual),
            "ai" => Some(Self::Ai),
            "import" => Some(Self::Import),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum KnowledgeStatus {
    Active,
    Merged,
    Archived,
}

impl KnowledgeStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Merged => "merged",
            Self::Archived => "archived",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "active" => Some(Self::Active),
            "merged" => Some(Self::Merged),
            "archived" => Some(Self::Archived),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct KnowledgePoint {
    pub id: String,
    pub bank_id: String,
    pub parent_id: Option<String>,
    pub name: String,
    pub description: Option<String>,
    pub origin: KnowledgeOrigin,
    pub source_ai_job_id: Option<String>,
    pub source_document_id: Option<String>,
    pub source_page_numbers: Vec<i64>,
    pub source_snapshot: Option<Value>,
    pub source_excerpt: Option<String>,
    pub status: KnowledgeStatus,
    pub merged_into_id: Option<String>,
    pub sort_order: i32,
    pub revision: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub deleted_at: Option<i64>,
}
