use thiserror::Error;

#[derive(Debug, Error)]
pub enum DocumentFileError {
    #[error("文件不存在: {0}")]
    NotFound(String),
    #[error("文件路径无效: {0}")]
    InvalidPath(String),
    #[error("文件系统错误: {0}")]
    Io(String),
}
