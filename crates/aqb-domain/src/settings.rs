use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub struct AppSetting {
    pub id: String,
    pub key: String,
    pub value: Value,
    pub category: String,
    pub description: Option<String>,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
}
