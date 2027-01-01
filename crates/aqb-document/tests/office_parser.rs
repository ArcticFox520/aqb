use std::io::{Cursor, Write};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use aqb_application::document::{
    DocumentLimits, DocumentParser, ParseConfig, ParseError, ParseRequest, ParsedDocument,
};
use aqb_document::{
    CommandError, CommandOutput, CommandRunner, DocumentEngineOptions, ExternalDocumentParser,
};
use aqb_domain::{DocumentPageStatus, ExtractionMethod};
use async_trait::async_trait;
use rust_xlsxwriter::Workbook;
use tempfile::tempdir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

struct MissingRunner;

#[async_trait]
impl CommandRunner for MissingRunner {
    async fn run(
        &self,
        program: &str,
        _args: &[String],
        _timeout: Duration,
        _cancel: Arc<AtomicBool>,
    ) -> Result<CommandOutput, CommandError> {
        Err(CommandError::not_found(program))
    }
}

fn parser() -> ExternalDocumentParser {
    ExternalDocumentParser::with_runner(
        Arc::new(MissingRunner),
        DocumentEngineOptions::default(),
        DocumentLimits::default(),
    )
}

fn zip_entries(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut cursor);
        for (name, content) in entries {
            writer
                .start_file(*name, SimpleFileOptions::default())
                .expect("start zip entry");
            writer.write_all(content).expect("write zip entry");
        }
        writer.finish().expect("finish zip");
    }
    cursor.into_inner()
}

async fn parse_fixture(
    parser: &ExternalDocumentParser,
    bytes: &[u8],
    filename: &str,
) -> Result<ParsedDocument, ParseError> {
    let temp = tempdir().expect("tempdir");
    let source = temp.path().join(filename);
    std::fs::write(&source, bytes).expect("write fixture");
    let workspace = temp.path().join("work");
    std::fs::create_dir_all(&workspace).expect("workspace");
    parser
        .parse(ParseRequest {
            document_id: "doc-office".to_owned(),
            original_filename: filename.to_owned(),
            source_path: source,
            workspace_dir: workspace,
            config: ParseConfig::default(),
            cancel: Arc::new(AtomicBool::new(false)),
        })
        .await
}

const DOCX_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
<w:p><w:r><w:t>First paragraph</w:t></w:r></w:p>
<w:tbl>
  <w:tr>
    <w:tc><w:p><w:r><w:t>A1</w:t></w:r></w:p></w:tc>
    <w:tc><w:p><w:r><w:t>B1</w:t></w:r></w:p></w:tc>
  </w:tr>
</w:tbl>
<w:p><w:r><w:t>Before break</w:t></w:r><w:r><w:br w:type="page"/></w:r><w:r><w:t>After break</w:t></w:r></w:p>
<w:p><w:r><w:t>Second page</w:t></w:r></w:p>
</w:body></w:document>"#;

#[tokio::test]
async fn docx_extracts_paragraphs_tables_and_page_breaks() {
    let bytes = zip_entries(&[("word/document.xml", DOCX_XML.as_bytes())]);
    let parsed = parse_fixture(&parser(), &bytes, "notes.docx")
        .await
        .expect("parse docx");
    assert_eq!(parsed.pages.len(), 2);

    let first = &parsed.pages[0];
    assert_eq!(first.page_no, 1);
    assert_eq!(first.status, DocumentPageStatus::Succeeded);
    assert_eq!(first.extraction_method, Some(ExtractionMethod::Text));
    assert_eq!(
        first.text.as_deref(),
        Some("First paragraph\nA1\tB1\nBefore break")
    );
    assert_eq!(
        first.char_count,
        "First paragraph\nA1\tB1\nBefore break".chars().count() as i64
    );
    assert!(first.image_file.is_none());
    assert_eq!(first.width, None);
    assert_eq!(first.height, None);

    let second = &parsed.pages[1];
    assert_eq!(second.page_no, 2);
    assert_eq!(second.status, DocumentPageStatus::Succeeded);
    assert_eq!(second.extraction_method, Some(ExtractionMethod::Text));
    assert_eq!(second.text.as_deref(), Some("After break\nSecond page"));
    assert!(second.image_file.is_none());
}

const PPTX_PRESENTATION: &str = r#"<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><p:sldIdLst><p:sldId id="256" r:id="rIdB"/><p:sldId id="257" r:id="rIdA"/></p:sldIdLst></p:presentation>"#;
const PPTX_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rIdA" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/><Relationship Id="rIdB" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide2.xml"/></Relationships>"#;

fn slide_xml(text: &str) -> String {
    format!(
        r#"<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:cSld><p:spTree><p:sp><p:txBody><a:p><a:r><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#
    )
}

#[tokio::test]
async fn pptx_follows_presentation_slide_order() {
    let slide_one = slide_xml("First file");
    let slide_two = slide_xml("Second file");
    let bytes = zip_entries(&[
        ("ppt/presentation.xml", PPTX_PRESENTATION.as_bytes()),
        ("ppt/_rels/presentation.xml.rels", PPTX_RELS.as_bytes()),
        ("ppt/slides/slide1.xml", slide_one.as_bytes()),
        ("ppt/slides/slide2.xml", slide_two.as_bytes()),
    ]);
    let parsed = parse_fixture(&parser(), &bytes, "deck.pptx")
        .await
        .expect("parse pptx");
    assert_eq!(parsed.pages.len(), 2);
    assert_eq!(parsed.pages[0].text.as_deref(), Some("Second file"));
    assert_eq!(parsed.pages[1].text.as_deref(), Some("First file"));
    for page in &parsed.pages {
        assert_eq!(page.status, DocumentPageStatus::Succeeded);
        assert_eq!(page.extraction_method, Some(ExtractionMethod::Text));
        assert!(page.image_file.is_none());
    }
}

#[tokio::test]
async fn xlsx_sheets_use_formulas_and_skip_empty_rows() {
    let mut workbook = Workbook::new();
    {
        let sheet = workbook.add_worksheet();
        sheet.set_name("Sheet1").expect("name sheet");
        sheet.write_string(0, 0, "Name").expect("write");
        sheet.write_string(0, 1, "Value").expect("write");
        sheet.write_string(1, 0, "A").expect("write");
        sheet.write_number(1, 1, 10.0).expect("write");
        sheet.write_formula(3, 0, "=B2*2").expect("write formula");
    }
    {
        let sheet = workbook.add_worksheet();
        sheet.set_name("Second").expect("name sheet");
        sheet.write_string(0, 0, "X").expect("write");
        sheet.write_string(0, 1, "Y").expect("write");
        sheet.write_string(1, 0, "1").expect("write");
        sheet.write_string(1, 1, "2").expect("write");
    }
    let bytes = workbook.save_to_buffer().expect("save xlsx");
    let parsed = parse_fixture(&parser(), &bytes, "book.xlsx")
        .await
        .expect("parse xlsx");
    assert_eq!(parsed.pages.len(), 2);

    let first = &parsed.pages[0];
    assert_eq!(first.status, DocumentPageStatus::Succeeded);
    assert_eq!(first.extraction_method, Some(ExtractionMethod::Text));
    let first_text = first.text.as_deref().expect("sheet text");
    assert_eq!(
        first_text.lines().collect::<Vec<_>>(),
        vec!["Sheet1", "Name\tValue", "A\t10", "B2*2"]
    );
    assert!(first.image_file.is_none());

    let second = &parsed.pages[1];
    let second_text = second.text.as_deref().expect("sheet text");
    assert_eq!(
        second_text.lines().collect::<Vec<_>>(),
        vec!["Second", "X\tY", "1\t2"]
    );
}

fn oversized_docx_zip() -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut cursor);
        writer
            .start_file("word/document.xml", SimpleFileOptions::default())
            .expect("start document");
        writer
            .write_all(DOCX_XML.as_bytes())
            .expect("write document");
        writer
            .start_file(
                "word/big.bin",
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
            )
            .expect("start big entry");
        let chunk = vec![0_u8; 64 * 1024];
        for _ in 0..1_601 {
            writer.write_all(&chunk).expect("write big entry");
        }
        writer.finish().expect("finish zip");
    }
    cursor.into_inner()
}

#[tokio::test]
async fn ooxml_rejects_bad_zip_and_oversized_entries() {
    let bad_magic = parse_fixture(&parser(), b"not a zip", "broken.docx")
        .await
        .expect_err("bad magic must fail");
    assert!(!bad_magic.retryable);
    assert!(!bad_magic.message.is_empty());

    let missing_main = zip_entries(&[("word/other.xml", b"<x/>")]);
    let missing = parse_fixture(&parser(), &missing_main, "missing.docx")
        .await
        .expect_err("missing main part must fail");
    assert!(!missing.retryable);
    assert!(!missing.message.is_empty());

    let oversized = parse_fixture(&parser(), &oversized_docx_zip(), "huge.docx")
        .await
        .expect_err("oversized entry must fail");
    assert!(!oversized.retryable);
    assert!(oversized.message.contains("上限"), "{oversized:?}");
}
