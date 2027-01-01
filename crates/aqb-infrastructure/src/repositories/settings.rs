use aqb_application::content::Page;
use aqb_application::repositories::{RepositoryError, SettingsRepository};
use aqb_application::settings::{SettingWrite, SettingsAuditEntry};
use aqb_common::now_ms;
use aqb_domain::AppSetting;
use async_trait::async_trait;
use serde_json::Value;
use sqlx::{FromRow, SqliteConnection};
use uuid::Uuid;

use crate::database::Database;

use super::database_error;

#[derive(Clone)]
pub struct SqliteSettingsRepository {
    database: Database,
}

impl SqliteSettingsRepository {
    pub fn new(database: Database) -> Self {
        Self { database }
    }
}

#[derive(FromRow)]
struct SettingRow {
    id: String,
    key: String,
    value_json: String,
    category: String,
    description: Option<String>,
    version: i64,
    created_at: i64,
    updated_at: i64,
}

impl SettingRow {
    fn into_domain(self) -> Result<AppSetting, RepositoryError> {
        let value = serde_json::from_str(&self.value_json)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        Ok(AppSetting {
            id: self.id,
            key: self.key,
            value,
            category: self.category,
            description: self.description,
            version: self.version,
            created_at: self.created_at,
            updated_at: self.updated_at,
        })
    }
}

#[derive(FromRow)]
struct ExistingSettingRow {
    id: String,
    value_json: String,
    version: i64,
}

#[derive(FromRow)]
struct AuditRow {
    id: String,
    setting_key: String,
    old_value_json: Option<String>,
    new_value_json: String,
    actor: String,
    version: i64,
    created_at: i64,
}

async fn get_setting_conn(
    conn: &mut SqliteConnection,
    key: &str,
) -> Result<Option<AppSetting>, RepositoryError> {
    let row = sqlx::query_as::<_, SettingRow>(
        "SELECT id, key, value_json, category, description, version, created_at, updated_at \
         FROM app_settings WHERE key = ?",
    )
    .bind(key)
    .fetch_optional(&mut *conn)
    .await
    .map_err(database_error)?;
    row.map(SettingRow::into_domain).transpose()
}

async fn write_setting_audited(
    conn: &mut SqliteConnection,
    write: &SettingWrite,
    now: i64,
) -> Result<AppSetting, RepositoryError> {
    let existing = sqlx::query_as::<_, ExistingSettingRow>(
        "SELECT id, value_json, version FROM app_settings WHERE key = ?",
    )
    .bind(&write.key)
    .fetch_optional(&mut *conn)
    .await
    .map_err(database_error)?;
    let current_version = existing.as_ref().map(|row| row.version).unwrap_or(0);
    if let Some(expected) = write.expected_version {
        if expected != current_version {
            return Err(RepositoryError::Conflict(
                "设置版本冲突，请刷新后重试".to_owned(),
            ));
        }
    }
    let new_version = current_version + 1;
    let value_json = serde_json::to_string(&write.value)
        .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
    let old_value_json = existing.as_ref().map(|row| row.value_json.clone());
    let id = existing
        .as_ref()
        .map(|row| row.id.clone())
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    if existing.is_some() {
        sqlx::query(
            "UPDATE app_settings SET value_json = ?, category = ?, description = ?, version = ?, \
             updated_at = ? WHERE key = ?",
        )
        .bind(&value_json)
        .bind(&write.category)
        .bind(&write.description)
        .bind(new_version)
        .bind(now)
        .bind(&write.key)
        .execute(&mut *conn)
        .await
        .map_err(database_error)?;
    } else {
        sqlx::query(
            "INSERT INTO app_settings \
             (id, key, value_json, category, description, version, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(&write.key)
        .bind(&value_json)
        .bind(&write.category)
        .bind(&write.description)
        .bind(new_version)
        .bind(now)
        .bind(now)
        .execute(&mut *conn)
        .await
        .map_err(database_error)?;
    }
    sqlx::query(
        "INSERT INTO settings_audit \
         (id, setting_key, old_value_json, new_value_json, actor, version, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(&write.key)
    .bind(old_value_json)
    .bind(&value_json)
    .bind(&write.actor)
    .bind(new_version)
    .bind(now)
    .execute(&mut *conn)
    .await
    .map_err(database_error)?;
    get_setting_conn(conn, &write.key)
        .await?
        .ok_or_else(|| RepositoryError::InvalidData("设置写入后无法读取".to_owned()))
}

#[async_trait]
impl SettingsRepository for SqliteSettingsRepository {
    async fn get(&self, key: &str) -> Result<Option<AppSetting>, RepositoryError> {
        let mut conn = self
            .database
            .pool()
            .acquire()
            .await
            .map_err(database_error)?;
        get_setting_conn(&mut conn, key).await
    }

    async fn list(&self) -> Result<Vec<AppSetting>, RepositoryError> {
        let rows = sqlx::query_as::<_, SettingRow>(
            "SELECT id, key, value_json, category, description, version, created_at, updated_at \
             FROM app_settings ORDER BY key",
        )
        .fetch_all(self.database.pool())
        .await
        .map_err(database_error)?;
        rows.into_iter().map(SettingRow::into_domain).collect()
    }

    async fn upsert(
        &self,
        key: &str,
        value: &Value,
        category: &str,
        description: Option<&str>,
    ) -> Result<AppSetting, RepositoryError> {
        self.upsert_audited(key, value, category, description, None, "system", now_ms())
            .await
    }

    async fn upsert_audited(
        &self,
        key: &str,
        value: &Value,
        category: &str,
        description: Option<&str>,
        expected_version: Option<i64>,
        actor: &str,
        now: i64,
    ) -> Result<AppSetting, RepositoryError> {
        let write = SettingWrite {
            key: key.to_owned(),
            value: value.clone(),
            category: category.to_owned(),
            description: description.map(str::to_owned),
            expected_version,
            actor: actor.to_owned(),
        };
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        let setting = write_setting_audited(&mut tx, &write, now).await?;
        tx.commit().await.map_err(database_error)?;
        Ok(setting)
    }

    async fn upsert_many_audited(
        &self,
        writes: &[SettingWrite],
        now: i64,
    ) -> Result<Vec<AppSetting>, RepositoryError> {
        let mut tx = self
            .database
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(database_error)?;
        let mut settings = Vec::with_capacity(writes.len());
        for write in writes {
            settings.push(write_setting_audited(&mut tx, write, now).await?);
        }
        tx.commit().await.map_err(database_error)?;
        Ok(settings)
    }

    async fn list_audit(
        &self,
        key: Option<&str>,
        page: i64,
        page_size: i64,
    ) -> Result<Page<SettingsAuditEntry>, RepositoryError> {
        let page = page.max(1);
        let page_size = page_size.clamp(1, 200);
        let offset = (page - 1) * page_size;
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM settings_audit WHERE (? IS NULL OR setting_key = ?)",
        )
        .bind(key)
        .bind(key)
        .fetch_one(self.database.pool())
        .await
        .map_err(database_error)?;
        let rows = sqlx::query_as::<_, AuditRow>(
            "SELECT id, setting_key, old_value_json, new_value_json, actor, version, created_at \
             FROM settings_audit WHERE (? IS NULL OR setting_key = ?) \
             ORDER BY created_at DESC, id DESC LIMIT ? OFFSET ?",
        )
        .bind(key)
        .bind(key)
        .bind(page_size)
        .bind(offset)
        .fetch_all(self.database.pool())
        .await
        .map_err(database_error)?;
        let mut items = Vec::with_capacity(rows.len());
        for row in rows {
            let old_value = row
                .old_value_json
                .as_deref()
                .map(serde_json::from_str)
                .transpose()
                .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
            let new_value = serde_json::from_str(&row.new_value_json)
                .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
            items.push(SettingsAuditEntry {
                id: row.id,
                setting_key: row.setting_key,
                old_value,
                new_value,
                actor: row.actor,
                version: row.version,
                created_at: row.created_at,
            });
        }
        Ok(Page {
            items,
            total,
            page,
            page_size,
        })
    }

    async fn schema_version(&self) -> Result<i64, RepositoryError> {
        sqlx::query_scalar(
            "SELECT COALESCE(MAX(version), 0) FROM _sqlx_migrations WHERE success = 1",
        )
        .fetch_one(self.database.pool())
        .await
        .map_err(database_error)
    }

    async fn delete(&self, key: &str) -> Result<bool, RepositoryError> {
        let result = sqlx::query("DELETE FROM app_settings WHERE key = ?")
            .bind(key)
            .execute(self.database.pool())
            .await
            .map_err(database_error)?;
        Ok(result.rows_affected() > 0)
    }
}
