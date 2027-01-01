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
            // The document parser exposes Tesseract's 0-100 percentage, while the
            // learning media contract (and answer_attachments constraint) uses 0-1.
            confidence: normalize_parser_confidence(result.ocr_confidence),
        })
    }
}

fn normalize_parser_confidence(value: Option<f64>) -> Option<f64> {
    value.map(|confidence| (confidence / 100.0).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use aqb_application::document::{
        DocumentCapabilities, ParseError, ParseRequest, ParsedDocument,
    };
    use std::path::PathBuf;

    #[derive(Clone)]
    struct FakeParser {
        confidence: Option<f64>,
    }

    #[async_trait]
    impl DocumentParser for FakeParser {
        async fn parse(&self, _request: ParseRequest) -> Result<ParsedDocument, ParseError> {
            Err(ParseError::permanent("not used"))
        }

        async fn ocr(
            &self,
            _request: OcrRequest,
        ) -> Result<aqb_application::document::OcrResult, ParseError> {
            Ok(aqb_application::document::OcrResult {
                text: "42".to_owned(),
                ocr_confidence: self.confidence,
            })
        }

        async fn capabilities(&self) -> DocumentCapabilities {
            unreachable!("capabilities are not used by recognize")
        }
    }

    #[tokio::test]
    async fn normalize_confidence() {
        assert_eq!(normalize_parser_confidence(None), None);
        assert_eq!(normalize_parser_confidence(Some(0.0)), Some(0.0));
        assert_eq!(normalize_parser_confidence(Some(85.5)), Some(0.855));
        assert_eq!(normalize_parser_confidence(Some(100.0)), Some(1.0));
        assert_eq!(normalize_parser_confidence(Some(250.0)), Some(1.0));
    }

    #[tokio::test]
    async fn ocr_adapter_stores_unit_interval_confidence() {
        let adapter = DocumentParserOcr::new(
            Arc::new(FakeParser {
                confidence: Some(92.0),
            }),
            None,
        );
        let result = adapter
            .recognize(
                &PathBuf::from("unused.png"),
                Arc::new(AtomicBool::new(false)),
            )
            .await
            .expect("recognize");
        assert_eq!(result.text, "42");
        assert_eq!(result.confidence, Some(0.92));
    }
}
