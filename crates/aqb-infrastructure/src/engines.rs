//! Bundled/external document engine resolution.
//!
//! Precedence: environment override > bundled `engines/` next to the
//! executable > system `PATH` / default command names.

use std::path::{Path, PathBuf};

use aqb_document::DocumentEngineOptions;

fn non_empty(lookup: &impl Fn(&str) -> Option<String>, key: &str) -> Option<String> {
    lookup(key)
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

/// Resolve document engine options from an injected environment lookup and the
/// executable directory (the latter may be `None` in tests/embedding).
pub fn resolve_document_engine_options<F>(
    lookup: F,
    executable_dir: Option<&Path>,
) -> DocumentEngineOptions
where
    F: Fn(&str) -> Option<String>,
{
    let tesseract_cmd = if let Some(value) = non_empty(&lookup, "AQB_NEXT_TESSERACT_CMD") {
        value
    } else {
        let bundled = executable_dir.map(|directory| {
            directory
                .join("engines")
                .join(format!("tesseract{}", std::env::consts::EXE_SUFFIX))
        });
        match bundled {
            Some(path) if path.is_file() => path.to_string_lossy().into_owned(),
            _ => "tesseract".to_owned(),
        }
    };
    let poppler_dir = if let Some(value) = non_empty(&lookup, "AQB_NEXT_POPPLER_DIR") {
        Some(PathBuf::from(value))
    } else {
        executable_dir
            .map(|directory| directory.join("engines").join("poppler"))
            .filter(|path| path.is_dir())
    };
    let default_ocr_languages =
        non_empty(&lookup, "AQB_NEXT_OCR_LANGUAGES").unwrap_or_else(|| "chi_sim+eng".to_owned());
    DocumentEngineOptions {
        poppler_dir,
        tesseract_cmd,
        default_ocr_languages,
    }
}
