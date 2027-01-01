//! SQLx implementations of inner-layer repository ports.

mod backups;
mod jobs;
mod settings;

use aqb_application::repositories::RepositoryError;

pub use backups::SqliteBackupRepository;
pub use jobs::SqliteJobRepository;
pub use settings::SqliteSettingsRepository;

pub(crate) fn database_error(error: sqlx::Error) -> RepositoryError {
    RepositoryError::Backend(error.to_string())
}
