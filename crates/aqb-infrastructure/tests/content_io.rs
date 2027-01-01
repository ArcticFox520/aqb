use std::io::Cursor;

use aqb_application::content::{
    ContentError, ExportFormat, ExportQuestion, ImportQuestion, QuestionCodec,
};
use aqb_domain::content::{Difficulty, QuestionOption, QuestionType, ReviewStatus, ScoringPoint};
use aqb_infrastructure::content::SpreadsheetQuestionCodec;
use calamine::{open_workbook_from_rs, Data, Reader, Xlsx};
use rust_xlsxwriter::Workbook;
use serde_json::{json, Value};

const LEGACY_HEADERS: [&str; 23] = [
    "题目ID",
    "题库",
    "分类",
    "题型",
    "题干",
    "选项A",
    "选项B",
    "选项C",
    "选项D",
    "选项E",
    "选项F",
    "正确答案",
    "解析",
    "难度",
    "分值",
    "评分标准",
    "知识点",
    "标签",
    "来源资料标题",
    "来源页码",
    "审核状态",
    "创建时间",
    "版本号",
];

const V2_HEADERS: [&str; 28] = [
    "题目ID",
    "题库",
    "分类",
    "题型",
    "题干",
    "选项A",
    "选项B",
    "选项C",
    "选项D",
    "选项E",
    "选项F",
    "正确答案",
    "解析",
    "难度",
    "分值",
    "评分标准",
    "知识点",
    "标签",
    "来源资料标题",
    "来源页码",
    "审核状态",
    "创建时间",
    "版本号",
    "选项JSON",
    "参考答案",
    "来源资料ID",
    "来源摘录",
    "格式版本",
];

fn sample_export() -> ExportQuestion {
    ExportQuestion {
        id: "q-1".to_owned(),
        bank_id: "bank-1".to_owned(),
        bank_name: "Bank".to_owned(),
        category_path: Some("Algebra/Matrix".to_owned()),
        question_type: QuestionType::SingleChoice,
        stem: "Pick X".to_owned(),
        options: vec![
            QuestionOption {
                key: "X".to_owned(),
                text: "First".to_owned(),
            },
            QuestionOption {
                key: "Y".to_owned(),
                text: "Second".to_owned(),
            },
        ],
        answer_json: Some(json!("X")),
        reference_answer: Some("Reference".to_owned()),
        explanation: Some("Because".to_owned()),
        difficulty: Difficulty::Hard,
        default_score: 2.5,
        scoring_rubric: vec![ScoringPoint {
            point: "core".to_owned(),
            score: 1.5,
            description: Some("desc".to_owned()),
        }],
        knowledge_point_paths: vec!["Math/Matrix".to_owned()],
        tag_names: vec!["tag1".to_owned(), "tag2".to_owned()],
        source_document_id: Some("doc-1".to_owned()),
        source_page_numbers: vec![1, 3],
        source_excerpt: Some("excerpt".to_owned()),
        review_status: ReviewStatus::Approved,
        current_version_no: 3,
        created_at: 1234,
    }
}

fn assert_imported_sample(imported: &ImportQuestion) {
    assert_eq!(imported.category_path.as_deref(), Some("Algebra/Matrix"));
    assert_eq!(imported.question_type, QuestionType::SingleChoice);
    assert_eq!(imported.stem, "Pick X");
    assert_eq!(imported.options.len(), 2);
    assert_eq!(imported.options[0].key, "X");
    assert_eq!(imported.options[1].key, "Y");
    assert_eq!(imported.answer_json, Some(json!("X")));
    assert_eq!(imported.reference_answer.as_deref(), Some("Reference"));
    assert_eq!(imported.explanation.as_deref(), Some("Because"));
    assert_eq!(imported.difficulty, Difficulty::Hard);
    assert_eq!(imported.default_score, 2.5);
    assert_eq!(imported.scoring_rubric.len(), 1);
    assert_eq!(imported.knowledge_point_paths, vec!["Math/Matrix"]);
    assert_eq!(imported.tag_names, vec!["tag1", "tag2"]);
    assert_eq!(imported.source_document_id.as_deref(), Some("doc-1"));
    assert_eq!(imported.source_page_numbers, vec![1, 3]);
    assert_eq!(imported.source_excerpt.as_deref(), Some("excerpt"));
}

#[test]
fn json_codec_roundtrips_and_accepts_supported_shapes() {
    let codec = SpreadsheetQuestionCodec;
    let bytes = codec
        .encode(ExportFormat::Json, &[sample_export()])
        .expect("encode json");
    let wrapper: Value = serde_json::from_slice(&bytes).expect("json wrapper");
    assert_eq!(wrapper["format"], "aqb-questions");
    assert_eq!(wrapper["format_version"], 2);
    assert_eq!(wrapper["questions"][0]["type"], "single_choice");
    assert_eq!(wrapper["questions"][0]["options"][0]["key"], "X");
    assert_eq!(wrapper["questions"][0]["bank_name"], "Bank");

    let rows = codec.decode("questions.json", &bytes).expect("decode json");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].row, 1);
    assert_imported_sample(rows[0].payload.as_ref().expect("row payload"));
}

#[test]
fn json_codec_accepts_bare_arrays_items_unknown_fields_and_records_bad_rows() {
    let codec = SpreadsheetQuestionCodec;
    let bare = serde_json::to_vec(&json!([
        {
            "id": "ignored-id",
            "bank_id": "ignored-bank",
            "review_status": "rejected",
            "type": "true_false",
            "stem": "True?",
            "answer_json": true,
            "unexpected": {"nested": true}
        },
        {
            "type": "single_choice"
        }
    ]))
    .expect("bare rows");
    let rows = codec.decode("rows.json", &bare).expect("decode bare");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].row, 1);
    assert_eq!(
        rows[0].payload.as_ref().expect("first row").question_type,
        QuestionType::TrueFalse
    );
    assert_eq!(rows[1].row, 2);
    assert!(rows[1].payload.is_err());
    assert!(!rows[1].payload.as_ref().expect_err("bad row").is_empty());

    let items = serde_json::to_vec(&json!({
        "items": [{
            "type": "fill_blank",
            "stem": "Blank",
            "answer_json": ["A", "B"]
        }]
    }))
    .expect("items wrapper");
    let rows = codec.decode("items.json", &items).expect("decode items");
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0].payload.as_ref().expect("row").question_type,
        QuestionType::FillBlank
    );
}

#[test]
fn json_codec_preserves_legacy_relation_fields() {
    let codec = SpreadsheetQuestionCodec;
    let legacy = serde_json::to_vec(&json!([{
        "id": "ignored-id",
        "bank_id": "ignored-bank",
        "category_id": "legacy-category-id",
        "分类": "Algebra/Matrix",
        "type": "single_choice",
        "stem": "Legacy JSON",
        "options": [
            {"key": "A", "text": "Alpha"},
            {"key": "B", "text": "Beta"}
        ],
        "answer_json": "A",
        "difficulty": "medium",
        "default_score": 2,
        "knowledge_point_ids": ["legacy-kp-id"],
        "knowledge_points": ["Math/Matrix", "Legacy Point(legacy-kp-id)"],
        "tag_ids": ["legacy-tag-id"],
        "tags": ["Tag A", "Tag B"],
        "review_status": "approved"
    }]))
    .expect("legacy rows");
    let rows = codec.decode("legacy.json", &legacy).expect("decode legacy");
    assert_eq!(rows.len(), 1);
    let imported = rows[0].payload.as_ref().expect("legacy payload");
    assert_eq!(imported.category_path.as_deref(), Some("Algebra/Matrix"));
    assert_eq!(
        imported.knowledge_point_paths,
        vec!["Math/Matrix", "Legacy Point(legacy-kp-id)"]
    );
    assert_eq!(imported.tag_names, vec!["Tag A", "Tag B"]);
}

#[test]
fn codec_rejects_empty_malformed_and_unsupported_inputs() {
    let codec = SpreadsheetQuestionCodec;
    for (filename, bytes) in [
        ("questions.json", &b""[..]),
        ("questions.json", &b"{"[..]),
        ("questions.json", &b"{\"questions\": {}}"[..]),
        ("questions.json", &b"{\"format\": \"aqb-questions\"}"[..]),
        ("questions.txt", &b"[]"[..]),
        ("questions.xlsx", &b"not an xlsx"[..]),
    ] {
        assert!(
            matches!(
                codec.decode(filename, bytes),
                Err(ContentError::Validation(_))
            ),
            "{filename} should be rejected with a validation error"
        );
    }
}

#[test]
fn xlsx_export_rejects_oversized_cell_text_as_validation() {
    let codec = SpreadsheetQuestionCodec;
    let mut row = sample_export();
    row.stem = "问".repeat(40_000);
    let error = codec
        .encode(ExportFormat::Xlsx, &[row])
        .expect_err("oversized xlsx cell must fail");
    assert!(
        matches!(error, ContentError::Validation(_)),
        "expected validation error, got {error:?}"
    );
    assert!(error.to_string().contains("Excel"), "{error}");
}

#[test]
fn xlsx_codec_roundtrips_v2_headers_options_and_source() {
    let codec = SpreadsheetQuestionCodec;
    let mut true_false = sample_export();
    true_false.id = "q-2".to_owned();
    true_false.question_type = QuestionType::TrueFalse;
    true_false.stem = "Is true?".to_owned();
    true_false.options = Vec::new();
    true_false.answer_json = Some(json!(true));
    true_false.reference_answer = None;
    true_false.scoring_rubric = Vec::new();
    true_false.source_document_id = None;
    true_false.source_page_numbers = Vec::new();
    true_false.source_excerpt = None;

    let bytes = codec
        .encode(ExportFormat::Xlsx, &[sample_export(), true_false])
        .expect("encode xlsx");
    let mut workbook: Xlsx<_> =
        open_workbook_from_rs(Cursor::new(bytes.clone())).expect("open workbook");
    let range = workbook
        .worksheet_range_at(0)
        .expect("sheet")
        .expect("range");
    let headers: Vec<String> = range
        .rows()
        .next()
        .expect("header row")
        .iter()
        .map(data_text)
        .collect();
    assert_eq!(headers, V2_HEADERS);

    let rows = codec.decode("questions.xlsx", &bytes).expect("decode xlsx");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].row, 2);
    assert_imported_sample(rows[0].payload.as_ref().expect("first payload"));
    let second = rows[1].payload.as_ref().expect("second payload");
    assert_eq!(second.question_type, QuestionType::TrueFalse);
    assert_eq!(second.answer_json, Some(json!(true)));
    assert!(second.options.is_empty());
}

#[test]
fn legacy_23_column_xlsx_imports_aliases_answers_and_captures_bad_rows() {
    let codec = SpreadsheetQuestionCodec;
    let rows = vec![
        vec![
            "",
            "",
            "Algebra/Matrix",
            "单选题",
            "Single legacy",
            "Alpha",
            "Beta",
            "",
            "",
            "",
            "",
            "A",
            "Because",
            "简单",
            "2.5",
            "[]",
            "Math/Matrix",
            "重点;考试",
            "",
            "1,2",
            "approved",
            "",
            "1",
        ],
        vec![
            "",
            "",
            "",
            "short_answer",
            "Subjective",
            "",
            "",
            "",
            "",
            "",
            "",
            "参考答案文本",
            "",
            "medium",
            "3",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "2",
        ],
        vec![
            "",
            "",
            "",
            "填空",
            "Fill blank",
            "",
            "",
            "",
            "",
            "",
            "",
            "a;b",
            "",
            "困难",
            "1",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "1",
        ],
        vec![
            "",
            "",
            "",
            "true_false",
            "True false",
            "",
            "",
            "",
            "",
            "",
            "",
            "对",
            "",
            "easy",
            "1",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "1",
        ],
        vec![
            "",
            "",
            "",
            "多选题",
            "Multiple",
            "Alpha",
            "Beta",
            "Gamma",
            "",
            "",
            "",
            "A,B",
            "",
            "中等",
            "1",
            "",
            "数学(legacy-kp)",
            "",
            "",
            "",
            "",
            "",
            "1",
        ],
        vec![
            "",
            "",
            "",
            "未知题型",
            "Bad row",
            "A",
            "B",
            "",
            "",
            "",
            "",
            "A",
            "",
            "简单",
            "1",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "1",
        ],
    ];
    let bytes = build_workbook(&LEGACY_HEADERS, &rows);
    let decoded = codec.decode("legacy.xlsx", &bytes).expect("decode legacy");

    assert_eq!(decoded.len(), 6);
    assert_eq!(decoded[0].row, 2);
    let first = decoded[0].payload.as_ref().expect("single");
    assert_eq!(first.question_type, QuestionType::SingleChoice);
    assert_eq!(first.difficulty, Difficulty::Easy);
    assert_eq!(first.default_score, 2.5);
    assert_eq!(first.category_path.as_deref(), Some("Algebra/Matrix"));
    assert_eq!(first.knowledge_point_paths, vec!["Math/Matrix"]);
    assert_eq!(first.tag_names, vec!["重点", "考试"]);
    assert_eq!(first.answer_json, Some(json!("A")));
    assert!(first.reference_answer.is_none());
    assert_eq!(first.source_page_numbers, vec![1, 2]);

    let subjective = decoded[1].payload.as_ref().expect("subjective");
    assert_eq!(subjective.question_type, QuestionType::ShortAnswer);
    assert_eq!(subjective.reference_answer.as_deref(), Some("参考答案文本"));
    assert!(subjective.answer_json.is_none());
    assert_eq!(subjective.difficulty, Difficulty::Medium);

    let fill = decoded[2].payload.as_ref().expect("fill");
    assert_eq!(fill.question_type, QuestionType::FillBlank);
    assert_eq!(fill.answer_json, Some(json!(["a", "b"])));
    assert!(fill.reference_answer.is_none());

    let true_false = decoded[3].payload.as_ref().expect("true false");
    assert_eq!(true_false.answer_json, Some(json!(true)));

    let multiple = decoded[4].payload.as_ref().expect("multiple");
    assert_eq!(multiple.answer_json, Some(json!(["A", "B"])));
    assert_eq!(multiple.knowledge_point_paths, vec!["数学(legacy-kp)"]);

    assert_eq!(decoded[5].row, 7);
    assert!(decoded[5].payload.is_err());
}

fn build_workbook(headers: &[&str], rows: &[Vec<&str>]) -> Vec<u8> {
    let mut workbook = Workbook::new();
    {
        let sheet = workbook.add_worksheet();
        for (col, header) in headers.iter().enumerate() {
            sheet
                .write_string(0, col as u16, *header)
                .expect("write header");
        }
        for (row_index, row) in rows.iter().enumerate() {
            for (col, value) in row.iter().enumerate() {
                sheet
                    .write_string((row_index + 1) as u32, col as u16, *value)
                    .expect("write cell");
            }
        }
    }
    workbook.save_to_buffer().expect("save workbook")
}

fn data_text(cell: &Data) -> String {
    match cell {
        Data::String(value) => value.clone(),
        Data::Int(value) => value.to_string(),
        Data::Float(value) => value.to_string(),
        Data::Bool(value) => value.to_string(),
        _ => String::new(),
    }
}
