use std::collections::BTreeMap;
use std::io::{Cursor, Write};

use aqb_common::ErrorCode;
use aqb_domain::document::{validate_original_filename, validate_upload_format, UploadKind};
use aqb_domain::{
    AiCapability, AiCapabilityKind, AiCapabilitySource, AiPurpose, DocumentPageStatus,
    DocumentStatus, ExtractionMethod, GenerationStatus, GenerationTaskType, JobKind,
};

fn zip_with(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut cursor);
        let options = zip::write::SimpleFileOptions::default();
        for (name, content) in entries {
            writer.start_file(*name, options).expect("start zip entry");
            writer
                .write_all(content.as_bytes())
                .expect("write zip entry");
        }
        writer.finish().expect("finish zip");
    }
    cursor.into_inner()
}

#[test]
fn job_kind_no_longer_exposes_document_analysis() {
    assert_eq!(JobKind::parse("document_analysis"), None);
    assert_eq!(
        JobKind::parse("document_parse"),
        Some(JobKind::DocumentParse)
    );
    assert_eq!(JobKind::parse("ocr"), Some(JobKind::Ocr));
    assert_eq!(JobKind::parse("unknown"), None);
}

#[test]
fn upload_format_requires_matching_magic() {
    let pdf = validate_upload_format("x.pdf", b"%PDF-1.7\n").expect("pdf magic");
    assert_eq!(pdf.kind, UploadKind::Pdf);
    assert_eq!(pdf.extension, "pdf");
    assert_eq!(pdf.mime_type, "application/pdf");
    assert!(!pdf.is_image);

    assert!(validate_upload_format("x.pdf", b"\x89PNG\r\n\x1a\n").is_err());

    let plain_zip = zip_with(&[("notes.txt", "hello")]);
    assert!(
        validate_upload_format("x.docx", &plain_zip).is_err(),
        "a plain zip is not a docx"
    );
    let docx = zip_with(&[("word/document.xml", "<w:document/>")]);
    let docx_format = validate_upload_format("x.docx", &docx).expect("docx magic");
    assert_eq!(docx_format.kind, UploadKind::Docx);
    assert_eq!(
        docx_format.mime_type,
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
    );

    let png = validate_upload_format("x.png", b"\x89PNG\r\n\x1a\nrest").expect("png magic");
    assert_eq!(png.kind, UploadKind::Png);
    assert!(png.is_image);
    let jpeg = validate_upload_format("x.jpeg", &[0xff, 0xd8, 0xff, 0xe0]).expect("jpeg magic");
    assert_eq!(jpeg.kind, UploadKind::Jpeg);
    assert!(jpeg.is_image);
    assert!(validate_original_filename("").is_err());
    assert!(validate_original_filename(&format!("{}.pdf", "a".repeat(300))).is_err());
    assert_eq!(
        validate_original_filename("dir\\nested/file.PDF").expect("basename"),
        "file.PDF"
    );
    assert!(validate_upload_format("x.txt", b"hello").is_err());
    assert!(validate_upload_format("no-extension", b"%PDF-").is_err());
}

#[test]
fn document_and_generation_status_roundtrip() {
    for value in [
        DocumentStatus::Uploaded,
        DocumentStatus::Queued,
        DocumentStatus::Parsing,
        DocumentStatus::Parsed,
        DocumentStatus::PartiallyParsed,
        DocumentStatus::Failed,
        DocumentStatus::Cancelled,
    ] {
        assert_eq!(DocumentStatus::parse(value.as_str()), Some(value));
    }
    assert_eq!(DocumentStatus::parse("unknown"), None);

    for value in [
        DocumentPageStatus::Pending,
        DocumentPageStatus::Succeeded,
        DocumentPageStatus::Failed,
        DocumentPageStatus::Skipped,
    ] {
        assert_eq!(DocumentPageStatus::parse(value.as_str()), Some(value));
    }
    for value in [ExtractionMethod::Text, ExtractionMethod::Ocr] {
        assert_eq!(ExtractionMethod::parse(value.as_str()), Some(value));
    }
    for value in [
        GenerationStatus::Pending,
        GenerationStatus::Running,
        GenerationStatus::Succeeded,
        GenerationStatus::Partial,
        GenerationStatus::Failed,
        GenerationStatus::Cancelled,
    ] {
        assert_eq!(GenerationStatus::parse(value.as_str()), Some(value));
    }
    for value in [
        GenerationTaskType::KnowledgeExtraction,
        GenerationTaskType::QuestionGeneration,
    ] {
        assert_eq!(GenerationTaskType::parse(value.as_str()), Some(value));
    }
}

#[test]
fn ai_purpose_exposes_content_and_learning_purposes() {
    for (raw, purpose) in [
        ("knowledge_extraction", AiPurpose::KnowledgeExtraction),
        ("question_generation", AiPurpose::QuestionGeneration),
        ("text_grading", AiPurpose::TextGrading),
        ("image_recognition", AiPurpose::ImageRecognition),
        ("image_grading", AiPurpose::ImageGrading),
    ] {
        assert_eq!(AiPurpose::parse(raw), Some(purpose));
        assert_eq!(purpose.as_str(), raw);
    }
    assert_eq!(AiPurpose::parse("document_analysis"), None);
    assert_eq!(AiPurpose::parse("future_purpose"), None);
}

#[test]
fn ai_capability_serde_shape() {
    let mut capabilities = BTreeMap::new();
    capabilities.insert(
        AiCapabilityKind::JsonMode,
        AiCapability {
            supported: Some(true),
            source: AiCapabilitySource::Probe,
            checked_at: Some(1),
            note: None,
        },
    );
    capabilities.insert(
        AiCapabilityKind::Vision,
        AiCapability {
            supported: None,
            source: AiCapabilitySource::Default,
            checked_at: None,
            note: Some("unknown".to_owned()),
        },
    );
    let value = serde_json::to_value(&capabilities).expect("serialize capabilities");
    assert_eq!(value["json_mode"]["supported"], true);
    assert_eq!(value["json_mode"]["source"], "probe");
    assert_eq!(value["vision"]["supported"], serde_json::Value::Null);
    assert_eq!(value["vision"]["source"], "default");
}

#[test]
fn new_error_codes_have_stable_values() {
    assert_eq!(ErrorCode::FileTooLarge.as_i32(), 41301);
    assert_eq!(ErrorCode::UnsupportedMedia.as_i32(), 41501);
    assert_eq!(ErrorCode::ModelCapability.as_i32(), 40905);
}
