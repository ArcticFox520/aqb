//! Process-wide operation gate shared by HTTP/Tauri writes, workers and backups.
//!
//! Shared permits represent ordinary writes; an exclusive permit represents a
//! backup or restore that requires writers to stop. The gate is process-local;
//! cross-process ownership is enforced separately by the data-root instance lock.

use std::sync::Arc;

use tokio::sync::{OwnedRwLockReadGuard, OwnedRwLockWriteGuard, RwLock};

/// Cloneable async read/write gate. Cloning shares the same underlying lock.
#[derive(Clone, Debug, Default)]
pub struct OperationGate {
    inner: Arc<RwLock<()>>,
}

impl OperationGate {
    pub fn new() -> Self {
        Self::default()
    }

    /// Try to take a shared permit immediately, returning `None` if an
    /// exclusive permit is held (or a writer is waiting).
    pub fn try_shared(&self) -> Option<OwnedRwLockReadGuard<()>> {
        self.inner.clone().try_read_owned().ok()
    }

    /// Wait for a shared permit. Drops when the guard is dropped.
    pub async fn acquire_shared(self) -> OwnedRwLockReadGuard<()> {
        self.inner.read_owned().await
    }

    /// Wait for an exclusive permit. Writers and readers are blocked until the
    /// guard is dropped.
    pub async fn acquire_exclusive(self) -> OwnedRwLockWriteGuard<()> {
        self.inner.write_owned().await
    }

    /// Try to take an exclusive permit without waiting.
    pub fn try_exclusive(&self) -> Option<OwnedRwLockWriteGuard<()>> {
        self.inner.clone().try_write_owned().ok()
    }
}
