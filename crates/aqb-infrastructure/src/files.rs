//! Content-addressed-style file storage under the isolated data root.
//!
//! Stored names are generated UUIDs; the original filename is metadata only.
//! All paths are validated before touching the filesystem and are checked
//! against the resolved storage directory to prevent traversal and symlink
//! escapes.

use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;
use uuid::Uuid;

use crate::paths::DataPaths;

/// Prefix for temporary files that must never be included in backups.
pub(crate) const FILE_TEMP_PREFIX: &str = ".aqb-file-";

/// Logical storage bucket under `data/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageArea {
    Uploads,
    Documents,
    Pages,
    Answers,
    Exports,
}

impl StorageArea {
    fn dir(self, paths: &DataPaths) -> PathBuf {
        match self {
            Self::Uploads => paths.uploads_dir(),
            Self::Documents => paths.documents_dir(),
            Self::Pages => paths.pages_dir(),
            Self::Answers => paths.answers_dir(),
            Self::Exports => paths.exports_dir(),
        }
    }
}

/// Metadata describing a saved file. The stored name is never the original
/// filename.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredFile {
    pub original_filename: String,
    pub relative_path: String,
    pub size_bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Error)]
pub enum FileStorageError {
    #[error("invalid storage path: {0}")]
    InvalidPath(String),
    #[error("file not found: {0}")]
    NotFound(String),
    #[error("file must stay inside its storage area: {0}")]
    OutsideArea(String),
    #[error("filesystem error: {0}")]
    Io(#[from] io::Error),
}

/// File storage rooted at [`DataPaths`].
#[derive(Debug, Clone)]
pub struct FileStorage {
    paths: DataPaths,
}

impl FileStorage {
    pub fn new(paths: DataPaths) -> Self {
        Self { paths }
    }

    /// Save bytes under a generated name, preserving a sanitized extension.
    pub fn save(
        &self,
        area: StorageArea,
        original_filename: Option<&str>,
        bytes: &[u8],
    ) -> Result<StoredFile, FileStorageError> {
        let original_filename = sanitize_filename(original_filename.unwrap_or("unnamed"));
        let extension = sanitize_extension(Path::new(&original_filename));
        let stored_name = match extension {
            Some(extension) => format!("{}.{extension}", Uuid::new_v4().simple()),
            None => Uuid::new_v4().simple().to_string(),
        };

        let dir = self.prepare_area(area)?;
        let target = dir.join(&stored_name);
        ensure_inside(&dir, &target)?;

        let mut temporary = tempfile::Builder::new()
            .prefix(FILE_TEMP_PREFIX)
            .tempfile_in(&dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            temporary
                .as_file()
                .set_permissions(std::fs::Permissions::from_mode(0o600))?;
        }
        {
            let file = temporary.as_file_mut();
            file.write_all(bytes)?;
            file.flush()?;
            file.sync_all()?;
        }
        temporary
            .persist_noclobber(&target)
            .map_err(|error| FileStorageError::Io(error.error))?;

        Ok(StoredFile {
            original_filename,
            relative_path: stored_name,
            size_bytes: bytes.len() as u64,
            sha256: hex::encode(Sha256::digest(bytes)),
        })
    }

    /// Read a file previously saved in `area`.
    pub fn read(
        &self,
        area: StorageArea,
        relative_path: &str,
    ) -> Result<Vec<u8>, FileStorageError> {
        let relative = validate_relative_path(relative_path)?;
        let dir = self.area_dir(area)?;
        let target = dir.join(relative);
        ensure_inside(&dir, &target)?;
        match std::fs::read(&target) {
            Ok(bytes) => Ok(bytes),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                Err(FileStorageError::NotFound(relative_path.to_owned()))
            }
            Err(error) => Err(FileStorageError::Io(error)),
        }
    }

    /// Delete a stored file. Returns `false` when it does not exist.
    pub fn delete(&self, area: StorageArea, relative_path: &str) -> Result<bool, FileStorageError> {
        let relative = validate_relative_path(relative_path)?;
        let dir = self.area_dir(area)?;
        let target = dir.join(relative);
        ensure_inside(&dir, &target)?;
        match std::fs::remove_file(&target) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(FileStorageError::Io(error)),
        }
    }

    /// Resolve an existing file inside a storage area to a canonical absolute
    /// path. Traversal, absolute paths and symlink escapes are rejected.
    pub fn resolve_path(
        &self,
        area: StorageArea,
        relative_path: &str,
    ) -> Result<PathBuf, FileStorageError> {
        let relative = validate_relative_path(relative_path)?;
        let dir = self.area_dir(area)?;
        let target = dir.join(relative);
        let resolved = target.canonicalize().map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                FileStorageError::NotFound(relative_path.to_owned())
            } else {
                FileStorageError::Io(error)
            }
        })?;
        if !resolved.starts_with(&dir) {
            return Err(FileStorageError::OutsideArea(relative_path.to_owned()));
        }
        Ok(resolved)
    }

    /// Create (if needed) and resolve the storage area directory.
    fn prepare_area(&self, area: StorageArea) -> Result<PathBuf, FileStorageError> {
        let dir = area.dir(&self.paths);
        std::fs::create_dir_all(&dir)?;
        Ok(dir.canonicalize()?)
    }

    /// Ensure the storage area exists before resolving it for reads/deletes.
    fn area_dir(&self, area: StorageArea) -> Result<PathBuf, FileStorageError> {
        let dir = area.dir(&self.paths);
        std::fs::create_dir_all(&dir)?;
        dir.canonicalize().map_err(FileStorageError::Io)
    }
}

/// Strip directory components and control characters, keeping a display-safe
/// basename. Empty results fall back to `unnamed`.
fn sanitize_filename(raw: &str) -> String {
    let basename = raw.rsplit(['/', '\\']).next().unwrap_or(raw);
    let cleaned: String = basename
        .chars()
        .filter(|character| !character.is_control() && *character != '\0')
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "unnamed".to_owned()
    } else {
        trimmed.chars().take(255).collect()
    }
}

/// Keep only a short ASCII alphanumeric extension; anything else is dropped.
fn sanitize_extension(path: &Path) -> Option<String> {
    let extension = path.extension()?.to_str()?;
    if extension.is_empty() || extension.len() > 16 {
        return None;
    }
    if extension
        .chars()
        .all(|character| character.is_ascii_alphanumeric())
    {
        Some(extension.to_ascii_lowercase())
    } else {
        None
    }
}

/// Accept only relative paths made of plain components. This rejects absolute
/// paths, `..`, `.`, Windows prefixes and embedded backslash traversal.
fn validate_relative_path(relative_path: &str) -> Result<PathBuf, FileStorageError> {
    if relative_path.trim().is_empty() {
        return Err(FileStorageError::InvalidPath(relative_path.to_owned()));
    }
    if relative_path.contains('\\') || relative_path.contains(':') {
        return Err(FileStorageError::InvalidPath(relative_path.to_owned()));
    }
    let path = Path::new(relative_path);
    let mut validated = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => validated.push(part),
            _ => return Err(FileStorageError::InvalidPath(relative_path.to_owned())),
        }
    }
    if validated.as_os_str().is_empty() {
        return Err(FileStorageError::InvalidPath(relative_path.to_owned()));
    }
    Ok(validated)
}

/// Canonicalize the target (which also resolves symlinks) and require it to
/// remain under the canonical storage directory.
fn ensure_inside(dir: &Path, target: &Path) -> Result<(), FileStorageError> {
    match target.canonicalize() {
        Ok(resolved) => {
            if resolved.starts_with(dir) {
                Ok(())
            } else {
                Err(FileStorageError::OutsideArea(target.display().to_string()))
            }
        }
        // A missing target is handled by the caller. We cannot canonicalize
        // it, so confirm the lexical parent is still inside the area.
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let Some(parent) = target.parent() else {
                return Err(FileStorageError::OutsideArea(target.display().to_string()));
            };
            let resolved_parent = parent.canonicalize().map_err(FileStorageError::Io)?;
            if resolved_parent.starts_with(dir) {
                Ok(())
            } else {
                Err(FileStorageError::OutsideArea(target.display().to_string()))
            }
        }
        Err(error) => Err(FileStorageError::Io(error)),
    }
}
