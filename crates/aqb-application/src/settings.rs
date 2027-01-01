//! Unified whitelisted settings service with versioned updates and audit.

use std::sync::Arc;

use aqb_common::{AppError, ErrorCode};
use aqb_domain::content::{Difficulty, QuestionType};
use aqb_domain::AppSetting;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::content::Page;
use crate::learning::time::is_valid_timezone;
use crate::learning::{
    Clock, LearningRepository, LearningSettings, LearningSettingsView, Sm2Policy, StatsStateView,
    SystemClock,
};
use crate::repositories::{RepositoryError, SettingsRepository};

/// One writable setting entry returned by `GET /settings`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SettingEntry {
    pub key: String,
    pub value: Value,
    pub category: String,
    pub description: Option<String>,
    pub version: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct UpdateSettingRequest {
    pub value: Value,
    pub expected_version: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SettingChange {
    pub key: String,
    pub value: Value,
    pub expected_version: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct BatchUpdateSettingsRequest {
    pub changes: Vec<SettingChange>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SettingsAuditEntry {
    pub id: String,
    pub setting_key: String,
    pub old_value: Option<Value>,
    pub new_value: Value,
    pub actor: String,
    pub version: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SettingsReadOnly {
    pub sm2_policy: Sm2Policy,
    pub stats_state: StatsStateView,
    pub schema_version: i64,
    pub entry_mode: String,
    pub security_mode: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SettingsView {
    pub entries: Vec<SettingEntry>,
    pub read_only: SettingsReadOnly,
}

/// A validated write request. Repository implementations write this plus an
/// audit row inside one transaction.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingWrite {
    pub key: String,
    pub value: Value,
    pub category: String,
    pub description: Option<String>,
    pub expected_version: Option<i64>,
    pub actor: String,
}

/// Whitelisted settings in display order.
pub const WHITELIST_KEYS: &[&str] = &[
    "review.include_exams",
    "exam.auto_submit_on_timeout",
    "stats.timezone",
    "stats.subjective_correct_ratio",
    "backup.auto_interval_hours",
    "backup.retention_count",
    "generation.default_count",
    "generation.default_types",
    "generation.default_difficulty",
    "document.ocr_languages",
];

const MAX_OCR_LANGUAGE_LENGTH: usize = 200;
const MAX_OCR_LANGUAGE_TOKENS: usize = 16;

fn spec(key: &str) -> Option<(&'static str, &'static str)> {
    Some(match key {
        "review.include_exams" => ("review", "考试成绩是否更新复习调度"),
        "exam.auto_submit_on_timeout" => ("exam", "考试超时是否自动交卷"),
        "stats.timezone" => ("stats", "统计日期使用的 IANA 时区"),
        "stats.subjective_correct_ratio" => ("stats", "主观题判定为正确的得分率阈值（(0,1]）"),
        "backup.auto_interval_hours" => ("backup", "自动备份间隔小时数（0 关闭，最大 168）"),
        "backup.retention_count" => ("backup", "手动/自动备份保留数量（1-100）"),
        "generation.default_count" => ("generation", "生成题目的默认数量（1-50）"),
        "generation.default_types" => ("generation", "默认题型列表（非空合法题型）"),
        "generation.default_difficulty" => ("generation", "默认难度"),
        "document.ocr_languages" => ("document", "默认 OCR 语言（如 chi_sim+eng）"),
        _ => return None,
    })
}

fn default_value(key: &str) -> Option<Value> {
    Some(match key {
        "review.include_exams" => json!(false),
        "exam.auto_submit_on_timeout" => json!(true),
        "stats.timezone" => json!("Asia/Shanghai"),
        "stats.subjective_correct_ratio" => json!(0.6),
        "backup.auto_interval_hours" => json!(0),
        "backup.retention_count" => json!(20),
        "generation.default_count" => json!(10),
        "generation.default_types" => {
            json!([
                "single_choice",
                "multiple_choice",
                "true_false",
                "short_answer"
            ])
        }
        "generation.default_difficulty" => json!("medium"),
        "document.ocr_languages" => json!("chi_sim+eng"),
        _ => return None,
    })
}

fn validation(message: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::Validation, message.into())
}

fn map_repo(error: RepositoryError) -> AppError {
    match error {
        RepositoryError::Backend(message) | RepositoryError::InvalidData(message) => {
            AppError::new(ErrorCode::Internal, message)
        }
        RepositoryError::Conflict(message) => AppError::new(ErrorCode::Conflict, message),
        RepositoryError::NotFound(message) => AppError::new(ErrorCode::NotFound, message),
    }
}

fn validate_ocr_languages(value: &Value) -> Result<Value, String> {
    let raw = value
        .as_str()
        .ok_or_else(|| "OCR 语言必须是字符串".to_owned())?
        .trim();
    if raw.is_empty() {
        return Err("OCR 语言不能为空".to_owned());
    }
    if raw.chars().count() > MAX_OCR_LANGUAGE_LENGTH {
        return Err("OCR 语言配置过长".to_owned());
    }
    let parts: Vec<&str> = raw.split('+').collect();
    if parts.len() > MAX_OCR_LANGUAGE_TOKENS {
        return Err("OCR 语言数量超过上限".to_owned());
    }
    for part in &parts {
        if part.is_empty()
            || part.len() > 64
            || !part.chars().all(|character| {
                character.is_ascii_alphanumeric() || character == '_' || character == '-'
            })
        {
            return Err("OCR 语言格式无效".to_owned());
        }
    }
    Ok(Value::String(parts.join("+")))
}

/// Validate and normalize a setting value. Only whitelisted writable keys pass.
pub fn validate_setting_value(key: &str, value: &Value) -> Result<Value, String> {
    if key.starts_with("sm2.") || key == "ai.purpose_bindings" {
        return Err("只读设置不可直接修改".to_owned());
    }
    if spec(key).is_none() {
        return Err("未知设置项".to_owned());
    }
    match key {
        "review.include_exams" | "exam.auto_submit_on_timeout" => value
            .as_bool()
            .map(Value::Bool)
            .ok_or_else(|| "设置必须是布尔值".to_owned()),
        "stats.timezone" => {
            let timezone = value
                .as_str()
                .ok_or_else(|| "时区必须是字符串".to_owned())?
                .trim();
            if timezone.is_empty() || !is_valid_timezone(timezone) {
                return Err("时区不可用".to_owned());
            }
            Ok(Value::String(timezone.to_owned()))
        }
        "stats.subjective_correct_ratio" => {
            let ratio = value
                .as_f64()
                .filter(|ratio| ratio.is_finite() && *ratio > 0.0 && *ratio <= 1.0)
                .ok_or_else(|| "主观题正确率阈值必须大于 0 且不超过 1".to_owned())?;
            Ok(json!(ratio))
        }
        "backup.auto_interval_hours" => {
            let hours = value
                .as_i64()
                .filter(|hours| (0..=168).contains(hours))
                .ok_or_else(|| "自动备份间隔必须在 0 到 168 之间".to_owned())?;
            Ok(json!(hours))
        }
        "backup.retention_count" => {
            let count = value
                .as_i64()
                .filter(|count| (1..=100).contains(count))
                .ok_or_else(|| "备份保留数量必须在 1 到 100 之间".to_owned())?;
            Ok(json!(count))
        }
        "generation.default_count" => {
            let count = value
                .as_i64()
                .filter(|count| (1..=50).contains(count))
                .ok_or_else(|| "默认生成数量必须在 1 到 50 之间".to_owned())?;
            Ok(json!(count))
        }
        "generation.default_types" => {
            let items = value
                .as_array()
                .ok_or_else(|| "默认题型必须是数组".to_owned())?;
            if items.is_empty() {
                return Err("默认题型不能为空".to_owned());
            }
            let mut types: Vec<String> = Vec::new();
            for item in items {
                let raw = item
                    .as_str()
                    .ok_or_else(|| "默认题型必须是字符串数组".to_owned())?
                    .trim();
                let question_type =
                    QuestionType::parse(raw).ok_or_else(|| "默认题型包含未知题型".to_owned())?;
                let canonical = question_type.as_str().to_owned();
                if !types.contains(&canonical) {
                    types.push(canonical);
                }
            }
            Ok(Value::Array(types.into_iter().map(Value::String).collect()))
        }
        "generation.default_difficulty" => {
            let raw = value
                .as_str()
                .ok_or_else(|| "默认难度必须是字符串".to_owned())?
                .trim();
            let difficulty = Difficulty::parse(raw).ok_or_else(|| "默认难度无效".to_owned())?;
            Ok(Value::String(difficulty.as_str().to_owned()))
        }
        "document.ocr_languages" => validate_ocr_languages(value),
        _ => Err("未知设置项".to_owned()),
    }
}

#[derive(Clone)]
pub struct SettingsService {
    settings: Arc<dyn SettingsRepository>,
    learning: Arc<dyn LearningRepository>,
    clock: Arc<dyn Clock>,
    entry_mode: String,
    security_mode: String,
}

impl SettingsService {
    pub fn new(
        settings: Arc<dyn SettingsRepository>,
        learning: Arc<dyn LearningRepository>,
    ) -> Self {
        Self {
            settings,
            learning,
            clock: Arc::new(SystemClock),
            entry_mode: "application".to_owned(),
            security_mode: "loopback".to_owned(),
        }
    }

    pub fn with_clock(mut self, clock: Arc<dyn Clock>) -> Self {
        self.clock = clock;
        self
    }

    pub fn with_runtime_info(
        mut self,
        entry_mode: impl Into<String>,
        security_mode: impl Into<String>,
    ) -> Self {
        self.entry_mode = entry_mode.into();
        self.security_mode = security_mode.into();
        self
    }

    pub async fn list(&self) -> Result<SettingsView, AppError> {
        let existing = self.settings.list().await.map_err(map_repo)?;
        let mut by_key: std::collections::HashMap<String, AppSetting> = existing
            .into_iter()
            .map(|setting| (setting.key.clone(), setting))
            .collect();
        let mut entries = Vec::with_capacity(WHITELIST_KEYS.len());
        for key in WHITELIST_KEYS {
            let (category, description) = spec(key).expect("whitelisted setting");
            let entry = match by_key.remove(*key) {
                Some(setting) => SettingEntry {
                    key: setting.key,
                    value: setting.value,
                    category: setting.category,
                    description: setting.description.or_else(|| Some(description.to_owned())),
                    version: setting.version,
                    updated_at: setting.updated_at,
                },
                None => SettingEntry {
                    key: (*key).to_owned(),
                    value: default_value(key).expect("default value"),
                    category: category.to_owned(),
                    description: Some(description.to_owned()),
                    version: 0,
                    updated_at: 0,
                },
            };
            entries.push(entry);
        }
        let stats_state = self.learning.stats_state().await.map_err(map_repo)?;
        let schema_version = self.settings.schema_version().await.map_err(map_repo)?;
        Ok(SettingsView {
            entries,
            read_only: SettingsReadOnly {
                sm2_policy: sm2_policy(),
                stats_state,
                schema_version,
                entry_mode: self.entry_mode.clone(),
                security_mode: self.security_mode.clone(),
            },
        })
    }

    pub async fn update_one(
        &self,
        key: &str,
        request: UpdateSettingRequest,
        actor: &str,
    ) -> Result<SettingEntry, AppError> {
        let write =
            self.prepare_write(key, &request.value, Some(request.expected_version), actor)?;
        let setting = self
            .settings
            .upsert_many_audited(std::slice::from_ref(&write), self.clock.now_ms())
            .await
            .map_err(map_repo)?;
        if is_stats_key(key) {
            self.learning
                .rebuild_stats(self.clock.now_ms())
                .await
                .map_err(map_repo)?;
        }
        let setting = setting.into_iter().next().expect("one setting");
        Ok(entry_from_setting(setting))
    }

    pub async fn update_batch(
        &self,
        request: BatchUpdateSettingsRequest,
        actor: &str,
    ) -> Result<SettingsView, AppError> {
        let mut seen = std::collections::HashSet::new();
        let mut writes = Vec::with_capacity(request.changes.len());
        for change in &request.changes {
            if !seen.insert(change.key.as_str()) {
                return Err(validation("批量设置包含重复键"));
            }
            writes.push(self.prepare_write(
                &change.key,
                &change.value,
                Some(change.expected_version),
                actor,
            )?);
        }
        if !writes.is_empty() {
            self.settings
                .upsert_many_audited(&writes, self.clock.now_ms())
                .await
                .map_err(map_repo)?;
            if writes.iter().any(|write| is_stats_key(&write.key)) {
                self.learning
                    .rebuild_stats(self.clock.now_ms())
                    .await
                    .map_err(map_repo)?;
            }
        }
        self.list().await
    }

    pub async fn update_learning_settings(
        &self,
        settings: LearningSettings,
        actor: &str,
    ) -> Result<LearningSettings, AppError> {
        let values = [
            ("review.include_exams", json!(settings.review_include_exams)),
            (
                "exam.auto_submit_on_timeout",
                json!(settings.exam_auto_submit_on_timeout),
            ),
            ("stats.timezone", json!(settings.stats_timezone)),
            (
                "stats.subjective_correct_ratio",
                json!(settings.stats_subjective_correct_ratio),
            ),
        ];
        let mut writes = Vec::with_capacity(values.len());
        for (key, value) in values {
            let current_version = self
                .settings
                .get(key)
                .await
                .map_err(map_repo)?
                .map(|setting| setting.version)
                .unwrap_or(0);
            writes.push(self.prepare_write(key, &value, Some(current_version), actor)?);
        }
        self.settings
            .upsert_many_audited(&writes, self.clock.now_ms())
            .await
            .map_err(map_repo)?;
        self.learning
            .rebuild_stats(self.clock.now_ms())
            .await
            .map_err(map_repo)?;
        self.learning
            .get_learning_settings()
            .await
            .map_err(map_repo)
    }

    pub async fn audit_list(
        &self,
        key: Option<&str>,
        page: i64,
        page_size: i64,
    ) -> Result<Page<SettingsAuditEntry>, AppError> {
        self.settings
            .list_audit(key, page, page_size)
            .await
            .map_err(map_repo)
    }

    pub async fn learning_settings_view(&self) -> Result<LearningSettingsView, AppError> {
        let settings = self
            .learning
            .get_learning_settings()
            .await
            .map_err(map_repo)?;
        let stats_state = self.learning.stats_state().await.map_err(map_repo)?;
        Ok(LearningSettingsView {
            settings,
            sm2_policy: sm2_policy(),
            stats_state,
        })
    }

    fn prepare_write(
        &self,
        key: &str,
        value: &Value,
        expected_version: Option<i64>,
        actor: &str,
    ) -> Result<SettingWrite, AppError> {
        let actor = actor.trim();
        if actor.is_empty() || actor.chars().count() > 64 {
            return Err(validation("设置操作者无效"));
        }
        let normalized = validate_setting_value(key, value).map_err(validation)?;
        let (category, description) = spec(key).ok_or_else(|| validation("未知设置项"))?;
        Ok(SettingWrite {
            key: key.to_owned(),
            value: normalized,
            category: category.to_owned(),
            description: Some(description.to_owned()),
            expected_version,
            actor: actor.to_owned(),
        })
    }
}

fn is_stats_key(key: &str) -> bool {
    matches!(key, "stats.timezone" | "stats.subjective_correct_ratio")
}

fn sm2_policy() -> Sm2Policy {
    Sm2Policy {
        initial_interval_days: 1.0,
        ease_default: 2.5,
        min_ease: 1.3,
        mastered_interval_days: 21.0,
    }
}

fn entry_from_setting(setting: AppSetting) -> SettingEntry {
    SettingEntry {
        key: setting.key,
        value: setting.value,
        category: setting.category,
        description: setting.description,
        version: setting.version,
        updated_at: setting.updated_at,
    }
}
