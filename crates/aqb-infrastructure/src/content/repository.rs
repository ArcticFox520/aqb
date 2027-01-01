use aqb_application::repositories::RepositoryError;

use crate::database::Database;

#[derive(Debug, Clone)]
pub struct SqliteContentRepository {
    pub(crate) database: Database,
}

impl SqliteContentRepository {
    pub fn new(database: Database) -> Self {
        Self { database }
    }
}

/// Map SQLite constraint failures to user-facing repository errors. Expected
/// validation is still performed before writes; this catches races and raw
/// trigger/foreign-key failures.
pub(crate) fn content_db_error(
    error: sqlx::Error,
    conflict: &str,
    invalid: &str,
) -> RepositoryError {
    if let sqlx::Error::Database(database_error) = &error {
        if database_error.is_unique_violation() {
            return RepositoryError::Conflict(conflict.to_owned());
        }
        if database_error.is_foreign_key_violation()
            || database_error.is_check_violation()
            || database_error.message().contains("constraint")
        {
            return RepositoryError::InvalidData(invalid.to_owned());
        }
    }
    RepositoryError::Backend(error.to_string())
}
