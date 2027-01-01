use aqb_application::repositories::{RepositoryError, SettingsRepository};
use aqb_common::now_ms;
use aqb_domain::AppSetting;
use async_trait::async_trait;
use serde_json::Value;
use sqlx::FromRow;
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

#[async_trait]
impl SettingsRepository for SqliteSettingsRepository {
    async fn get(&self, key: &str) -> Result<Option<AppSetting>, RepositoryError> {
        let row = sqlx::query_as::<_, SettingRow>(
            "SELECT id, key, value_json, category, description, version, created_at, updated_at \
             FROM app_settings WHERE key = ?",
        )
        .bind(key)
        .fetch_optional(self.database.pool())
        .await
        .map_err(database_error)?;
        row.map(SettingRow::into_domain).transpose()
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
        let value_json = serde_json::to_string(value)
            .map_err(|error| RepositoryError::InvalidData(error.to_string()))?;
        let now = now_ms();
        let row = sqlx::query_as::<_, SettingRow>(
            "INSERT INTO app_settings \
             (id, key, value_json, category, description, version, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, 1, ?, ?) \
             ON CONFLICT(key) DO UPDATE SET \
               value_json = excluded.value_json, \
               category = excluded.category, \
               description = excluded.description, \
               version = app_settings.version + 1, \
               updated_at = excluded.updated_at \
             RETURNING id, key, value_json, category, description, version, created_at, updated_at",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(key)
        .bind(value_json)
        .bind(category)
        .bind(description)
        .bind(now)
        .bind(now)
        .fetch_one(self.database.pool())
        .await
        .map_err(database_error)?;
        row.into_domain()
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
