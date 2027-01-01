//! Local OCR adapter reusing the Phase 4 document parser.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use aqb_application::document::{DocumentParser, OcrRequest, ParseConfig};
use aqb_application::learning::{ImageOcr, MediaError, OcrText};
use async_trait::async_trait;

#[derive(Clone)]
pub struct DocumentParserOcr {
    parser: Arc<dyn DocumentParser>,
    languages: Option<String>,
}

impl DocumentParserOcr {
    pub fn new(parser: Arc<dyn DocumentParser>, languages: Option<String>) -> Self {
        Self { parser, languages }
    }
}

#[async_trait]
impl ImageOcr for DocumentParserOcr {
    async fn available(&self) -> bool {
        self.parser.capabilities().await.tesseract.available
    }

    async fn recognize(&self, path: &Path, cancel: Arc<AtomicBool>) -> Result<OcrText, MediaError> {
        let result = self
            .parser
            .ocr(OcrRequest {
                page_no: 1,
                image_path: path.to_path_buf(),
                config: ParseConfig {
                    force_ocr: true,
                    ocr_languages: self.languages.clone(),
                    chunk_max_chars: 12_000,
                },
                cancel,
            })
            .await
            .map_err(|error| {
                if error.retryable {
                    MediaError::retryable(error.message)
                } else {
                    MediaError::invalid(error.message)
                }
            })?;
        Ok(OcrText {
            text: result.text,
            confidence: result.ocr_confidence,
        })
    }
}
