//! Cross-process exclusive lock for a single data root instance.
//!
//! Desktop and server must never open the same SQLite database concurrently.
//! The lock is an OS advisory lock on `data/.instance.lock` held for the whole
//! process lifetime; dropping it releases the lock.

use std::fs::{File, OpenOptions, TryLockError};
use std::io;

use crate::paths::DataPaths;
use crate::StorageError;

/// Held by an [`crate::bootstrap::AppRuntime`] for as long as the process uses
/// the data root. Dropping it releases the OS lock.
pub struct DataRootLock {
    file: File,
}

impl DataRootLock {
    /// Acquire the exclusive instance lock for `paths`.
    ///
    /// The data directory must exist (call `paths.ensure()` first in
    /// production); this function creates the lock file if needed.
    pub fn acquire(paths: &DataPaths) -> Result<Self, StorageError> {
        let lock_path = paths.instance_lock_path();
        if let Some(parent) = lock_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&lock_path)?;
        match file.try_lock() {
            Ok(()) => Ok(Self { file }),
            Err(TryLockError::WouldBlock) => Err(StorageError::DataRootLocked),
            Err(TryLockError::Error(error)) => Err(StorageError::Io(error)),
        }
    }

    /// Returns the lock file path for diagnostics/tests without exposing it to
    /// API responses or logs.
    pub fn lock_path(paths: &DataPaths) -> std::path::PathBuf {
        paths.instance_lock_path()
    }
}

impl Drop for DataRootLock {
    fn drop(&mut self) {
        let _: io::Result<()> = self.file.unlock();
    }
}

/// Exclusive maintenance lock used by restore coordination.
pub struct MaintenanceLock {
    file: File,
}

impl MaintenanceLock {
    pub fn acquire(paths: &DataPaths) -> Result<Self, StorageError> {
        let lock_path = paths.maintenance_lock_path();
        if let Some(parent) = lock_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&lock_path)?;
        match file.try_lock() {
            Ok(()) => Ok(Self { file }),
            Err(TryLockError::WouldBlock) => Err(StorageError::MaintenanceLocked),
            Err(TryLockError::Error(error)) => Err(StorageError::Io(error)),
        }
    }
}

impl Drop for MaintenanceLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}
