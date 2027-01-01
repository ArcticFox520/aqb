use std::path::Path;

use aqb_application::content::{
    ContentError, ExportFormat, ExportQuestion, ImportRow, QuestionCodec,
};

use super::{io_json, io_xlsx};

#[derive(Debug, Clone, Copy, Default)]
pub struct SpreadsheetQuestionCodec;

impl QuestionCodec for SpreadsheetQuestionCodec {
    fn decode(&self, filename: &str, bytes: &[u8]) -> Result<Vec<ImportRow>, ContentError> {
        let extension = Path::new(filename)
            .extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase);
        match extension.as_deref() {
            Some("json") => io_json::decode(bytes),
            Some("xlsx") => io_xlsx::decode(bytes),
            _ => Err(ContentError::Validation(
                "导入仅支持 .json 或 .xlsx 文件".to_owned(),
            )),
        }
    }

    fn encode(
        &self,
        format: ExportFormat,
        rows: &[ExportQuestion],
    ) -> Result<Vec<u8>, ContentError> {
        match format {
            ExportFormat::Json => io_json::encode(rows),
            ExportFormat::Xlsx => io_xlsx::encode(rows),
        }
    }
}
