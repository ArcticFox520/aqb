//! SQLite learning persistence and application adapters.

pub mod images;
pub mod ocr;
pub mod repository;

pub use images::{DefaultAnswerImageProcessor, FileAnswerFileStore};
pub use ocr::DocumentParserOcr;
pub use repository::SqliteLearningRepository;
