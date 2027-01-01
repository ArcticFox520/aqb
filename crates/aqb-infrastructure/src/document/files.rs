use aqb_application::document::{
    DocumentFileError, DocumentFileStore, StoredDocumentFile, StoredPageImage,
};
use async_trait::async_trait;

use crate::files::{FileStorage, FileStorageError, StorageArea};

#[derive(Debug, Clone)]
pub struct FileDocumentFileStore {
    storage: FileStorage,
}

impl FileDocumentFileStore {
    pub fn new(storage: FileStorage) -> Self {
        Self { storage }
    }
}

#[async_trait]
impl DocumentFileStore for FileDocumentFileStore {
    async fn save_document(
        &self,
        original_filename: &str,
        bytes: &[u8],
    ) -> Result<StoredDocumentFile, DocumentFileError> {
        let stored = self
            .storage
            .save(StorageArea::Documents, Some(original_filename), bytes)
            .map_err(map_error)?;
        Ok(StoredDocumentFile {
            relative_path: stored.relative_path,
            size_bytes: stored.size_bytes,
            sha256: stored.sha256,
        })
    }

    async fn resolve_document_path(
        &self,
        relative_path: &str,
    ) -> Result<std::path::PathBuf, DocumentFileError> {
        self.storage
            .resolve_path(StorageArea::Documents, relative_path)
            .map_err(map_error)
    }

    async fn save_page_image(
        &self,
        bytes: &[u8],
        extension: &str,
    ) -> Result<StoredPageImage, DocumentFileError> {
        let extension = extension.trim_start_matches('.');
        let filename = if extension.is_empty() {
            "page".to_owned()
        } else {
            format!("page.{extension}")
        };
        let stored = self
            .storage
            .save(StorageArea::Pages, Some(&filename), bytes)
            .map_err(map_error)?;
        Ok(StoredPageImage {
            relative_path: stored.relative_path,
            mime_type: image_mime_type(extension).to_owned(),
        })
    }

    async fn read_page_image(&self, relative_path: &str) -> Result<Vec<u8>, DocumentFileError> {
        self.storage
            .read(StorageArea::Pages, relative_path)
            .map_err(map_error)
    }

    async fn resolve_page_image_path(
        &self,
        relative_path: &str,
    ) -> Result<std::path::PathBuf, DocumentFileError> {
        self.storage
            .resolve_path(StorageArea::Pages, relative_path)
            .map_err(map_error)
    }

    async fn delete_page_image(&self, relative_path: &str) -> Result<bool, DocumentFileError> {
        self.storage
            .delete(StorageArea::Pages, relative_path)
            .map_err(map_error)
    }

    async fn delete_document(&self, relative_path: &str) -> Result<bool, DocumentFileError> {
        self.storage
            .delete(StorageArea::Documents, relative_path)
            .map_err(map_error)
    }
}

fn map_error(error: FileStorageError) -> DocumentFileError {
    match error {
        FileStorageError::NotFound(_) => DocumentFileError::NotFound("文件不存在".to_owned()),
        FileStorageError::InvalidPath(_) | FileStorageError::OutsideArea(_) => {
            DocumentFileError::InvalidPath("文件路径无效".to_owned())
        }
        FileStorageError::Io(_) => DocumentFileError::Io("文件存储访问失败".to_owned()),
    }
}

fn image_mime_type(extension: &str) -> &'static str {
    match extension.to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "tif" | "tiff" => "image/tiff",
        _ => "application/octet-stream",
    }
}
