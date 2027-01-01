use std::collections::HashMap;
use std::io::Cursor;

use aqb_application::content::{ContentError, ExportQuestion, ImportQuestion, ImportRow};
use aqb_domain::content::{Difficulty, QuestionOption, QuestionType, ScoringPoint};
use calamine::{open_workbook_from_rs, Data, Reader, Xlsx};
use rust_xlsxwriter::Workbook;
use serde_json::Value;

const HEADERS: [&str; 28] = [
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

const FORMAT_VERSION: f64 = 2.0;
const EXCEL_MAX_CELL_UTF16_UNITS: usize = 32_767;

pub(super) fn encode(rows: &[ExportQuestion]) -> Result<Vec<u8>, ContentError> {
    for (row_index, question) in rows.iter().enumerate() {
        for cell in export_cells(question) {
            if let ExportCell::Text(value) = cell {
                if value.encode_utf16().count() > EXCEL_MAX_CELL_UTF16_UNITS {
                    return Err(ContentError::Validation(format!(
                        "第 {} 行有文本超过 Excel 单元格限制（32767 字符），请改用 JSON 导出",
                        row_index + 2
                    )));
                }
            }
        }
    }
    let mut workbook = Workbook::new();
    {
        let sheet = workbook.add_worksheet();
        for (column, header) in HEADERS.iter().enumerate() {
            sheet
                .write_string(0, column as u16, *header)
                .map_err(xlsx_error)?;
        }
        for (row_index, question) in rows.iter().enumerate() {
            let row = (row_index + 1) as u32;
            let cells = export_cells(question);
            for (column, cell) in cells.iter().enumerate() {
                match cell {
                    ExportCell::Text(value) => {
                        sheet
                            .write_string(row, column as u16, value)
                            .map_err(xlsx_error)?;
                    }
                    ExportCell::Number(value) => {
                        sheet
                            .write_number(row, column as u16, *value)
                            .map_err(xlsx_error)?;
                    }
                    ExportCell::Empty => {}
                }
            }
        }
    }
    workbook.save_to_buffer().map_err(xlsx_error)
}

fn xlsx_error(error: rust_xlsxwriter::XlsxError) -> ContentError {
    match error {
        rust_xlsxwriter::XlsxError::MaxStringLengthExceeded => ContentError::Validation(
            "XLSX 单元格文本超过 Excel 限制（32767 字符），请改用 JSON 导出".to_owned(),
        ),
        other => ContentError::Internal(format!("XLSX 导出失败: {other}")),
    }
}

enum ExportCell {
    Text(String),
    Number(f64),
    Empty,
}

fn export_cells(question: &ExportQuestion) -> Vec<ExportCell> {
    let mut cells = Vec::with_capacity(HEADERS.len());
    cells.push(ExportCell::Text(question.id.clone()));
    cells.push(ExportCell::Text(question.bank_name.clone()));
    cells.push(text_or_empty(question.category_path.as_deref()));
    cells.push(ExportCell::Text(question.question_type.as_str().to_owned()));
    cells.push(ExportCell::Text(question.stem.clone()));
    for key in ["A", "B", "C", "D", "E", "F"] {
        let text = question
            .options
            .iter()
            .find(|option| option.key == key)
            .map(|option| option.text.clone());
        cells.push(text_or_empty(text.as_deref()));
    }
    cells.push(ExportCell::Text(answer_display(question)));
    cells.push(text_or_empty(question.explanation.as_deref()));
    cells.push(ExportCell::Text(question.difficulty.as_str().to_owned()));
    cells.push(ExportCell::Number(question.default_score));
    cells.push(ExportCell::Text(
        serde_json::to_string(&question.scoring_rubric).unwrap_or_else(|_| "[]".to_owned()),
    ));
    cells.push(ExportCell::Text(question.knowledge_point_paths.join(";")));
    cells.push(ExportCell::Text(question.tag_names.join(";")));
    cells.push(ExportCell::Empty);
    cells.push(ExportCell::Text(
        question
            .source_page_numbers
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join(","),
    ));
    cells.push(ExportCell::Text(question.review_status.as_str().to_owned()));
    cells.push(ExportCell::Number(question.created_at as f64));
    cells.push(ExportCell::Number(question.current_version_no as f64));
    cells.push(ExportCell::Text(
        serde_json::to_string(&question.options).unwrap_or_else(|_| "[]".to_owned()),
    ));
    cells.push(text_or_empty(question.reference_answer.as_deref()));
    cells.push(text_or_empty(question.source_document_id.as_deref()));
    cells.push(text_or_empty(question.source_excerpt.as_deref()));
    cells.push(ExportCell::Number(FORMAT_VERSION));
    cells
}

fn text_or_empty(value: Option<&str>) -> ExportCell {
    match value {
        Some(value) if !value.is_empty() => ExportCell::Text(value.to_owned()),
        _ => ExportCell::Empty,
    }
}

fn answer_display(question: &ExportQuestion) -> String {
    match &question.answer_json {
        Some(Value::String(value)) => value.clone(),
        Some(Value::Bool(value)) if question.question_type == QuestionType::TrueFalse => {
            if *value {
                "对".to_owned()
            } else {
                "错".to_owned()
            }
        }
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| match item {
                Value::String(value) => value.clone(),
                other => other.to_string(),
            })
            .collect::<Vec<_>>()
            .join(";"),
        Some(other) => other.to_string(),
        None => {
            if question.question_type.is_subjective() {
                question.reference_answer.clone().unwrap_or_default()
            } else {
                String::new()
            }
        }
    }
}

pub(super) fn decode(bytes: &[u8]) -> Result<Vec<ImportRow>, ContentError> {
    if bytes.is_empty() {
        return Err(ContentError::Validation("导入文件为空".to_owned()));
    }
    let mut workbook: Xlsx<_> = open_workbook_from_rs(Cursor::new(bytes.to_vec()))
        .map_err(|error| ContentError::Validation(format!("XLSX 文件格式无效: {error}")))?;
    let range = workbook
        .worksheet_range_at(0)
        .ok_or_else(|| ContentError::Validation("XLSX 文件缺少工作表".to_owned()))?
        .map_err(|error| ContentError::Validation(format!("XLSX 文件读取失败: {error}")))?;
    let mut rows = range.rows();
    let Some(header_row) = rows.next() else {
        return Err(ContentError::Validation("XLSX 工作表表头为空".to_owned()));
    };
    let headers: Vec<String> = header_row.iter().map(cell_text).collect();
    let columns = HeaderColumns::new(&headers)?;
    let start_row = range.start().map(|(row, _)| row).unwrap_or(0);
    let mut result = Vec::new();
    for (relative_row, row) in rows.enumerate() {
        if row.iter().all(|cell| cell_text(cell).is_empty()) {
            continue;
        }
        let sheet_row = i64::from(start_row) + relative_row as i64 + 2;
        let payload = build_import_question(&columns, row);
        result.push(ImportRow {
            row: sheet_row,
            payload,
        });
    }
    Ok(result)
}

struct HeaderColumns {
    columns: HashMap<String, usize>,
}

impl HeaderColumns {
    fn new(headers: &[String]) -> Result<Self, ContentError> {
        let columns: HashMap<String, usize> = headers
            .iter()
            .enumerate()
            .filter(|(_, header)| !header.is_empty())
            .map(|(index, header)| (header.clone(), index))
            .collect();
        for required in ["题型", "题干"] {
            if !columns.contains_key(required) {
                return Err(ContentError::Validation(format!(
                    "XLSX 表头缺少必需列: {required}"
                )));
            }
        }
        Ok(Self { columns })
    }

    fn index(&self, name: &str) -> Option<usize> {
        self.columns.get(name).copied()
    }
}

fn cell(row: &[Data], columns: &HeaderColumns, name: &str) -> String {
    columns
        .index(name)
        .and_then(|index| row.get(index))
        .map(cell_text)
        .unwrap_or_default()
}

fn cell_text(cell: &Data) -> String {
    let value = match cell {
        Data::String(value) => value.trim().to_owned(),
        Data::Int(value) => value.to_string(),
        Data::Float(value) => value.to_string(),
        Data::Bool(value) => value.to_string(),
        Data::DateTimeIso(value) | Data::DurationIso(value) => value.trim().to_owned(),
        _ => String::new(),
    };
    value.trim().to_owned()
}

fn build_import_question(columns: &HeaderColumns, row: &[Data]) -> Result<ImportQuestion, String> {
    let question_type_raw = cell(row, columns, "题型");
    let question_type = parse_question_type(&question_type_raw)
        .ok_or_else(|| format!("不支持的题型: {question_type_raw}"))?;
    let stem = cell(row, columns, "题干");
    let format_version = cell(row, columns, "格式版本");
    let is_v2 = match format_version.as_str() {
        "" | "1" => false,
        "2" => true,
        other => return Err(format!("不支持的格式版本: {other}")),
    };

    let options = if is_v2 {
        let raw = cell(row, columns, "选项JSON");
        if raw.is_empty() {
            legacy_options(row, columns)
        } else {
            serde_json::from_str::<Vec<QuestionOption>>(&raw)
                .map_err(|_| "选项JSON 必须是选项数组".to_owned())?
        }
    } else {
        legacy_options(row, columns)
    };

    let correct_raw = cell(row, columns, "正确答案");
    let reference_raw = if is_v2 {
        cell(row, columns, "参考答案")
    } else {
        String::new()
    };
    let reference_answer = if !reference_raw.is_empty() {
        Some(reference_raw)
    } else if question_type.is_subjective() && !correct_raw.is_empty() {
        Some(correct_raw.clone())
    } else {
        None
    };
    let answer_json = build_answer(question_type, &correct_raw)?;
    let difficulty = parse_difficulty(&cell(row, columns, "难度"))?;
    let default_score = {
        let raw = cell(row, columns, "分值");
        if raw.is_empty() {
            1.0
        } else {
            raw.parse::<f64>()
                .map_err(|_| "分值必须是数字".to_owned())?
        }
    };
    let scoring_rubric = {
        let raw = cell(row, columns, "评分标准");
        if raw.is_empty() {
            Vec::new()
        } else {
            serde_json::from_str::<Vec<ScoringPoint>>(&raw)
                .map_err(|_| "评分标准必须是 JSON 数组".to_owned())?
        }
    };
    let knowledge_point_paths = split_semicolon(&cell(row, columns, "知识点"));
    let tag_names = split_semicolon(&cell(row, columns, "标签"));
    let source_page_numbers = parse_pages(&cell(row, columns, "来源页码"))?;
    let category_path = {
        let raw = cell(row, columns, "分类");
        if raw.is_empty() {
            None
        } else {
            Some(raw)
        }
    };
    let explanation = {
        let raw = cell(row, columns, "解析");
        if raw.is_empty() {
            None
        } else {
            Some(raw)
        }
    };
    let source_document_id = if is_v2 {
        let raw = cell(row, columns, "来源资料ID");
        if raw.is_empty() {
            None
        } else {
            Some(raw)
        }
    } else {
        None
    };
    let source_excerpt = if is_v2 {
        let raw = cell(row, columns, "来源摘录");
        if raw.is_empty() {
            None
        } else {
            Some(raw)
        }
    } else {
        None
    };

    Ok(ImportQuestion {
        category_path,
        question_type,
        stem,
        options,
        answer_json,
        reference_answer,
        explanation,
        difficulty,
        default_score,
        scoring_rubric,
        knowledge_point_paths,
        tag_names,
        source_document_id,
        source_page_numbers,
        source_excerpt,
    })
}

fn legacy_options(row: &[Data], columns: &HeaderColumns) -> Vec<QuestionOption> {
    ["A", "B", "C", "D", "E", "F"]
        .into_iter()
        .filter_map(|key| {
            let text = cell(row, columns, &format!("选项{key}"));
            if text.is_empty() {
                None
            } else {
                Some(QuestionOption {
                    key: key.to_owned(),
                    text,
                })
            }
        })
        .collect()
}

fn parse_question_type(raw: &str) -> Option<QuestionType> {
    match raw.to_lowercase().as_str() {
        "single_choice" | "single" | "单选" | "单选题" => Some(QuestionType::SingleChoice),
        "multiple_choice" | "multiple" | "多选" | "多选题" => {
            Some(QuestionType::MultipleChoice)
        }
        "true_false" | "判断" | "判断题" => Some(QuestionType::TrueFalse),
        "fill_blank" | "填空" | "填空题" => Some(QuestionType::FillBlank),
        "short_answer" | "简答" | "简答题" => Some(QuestionType::ShortAnswer),
        "calculation" | "计算题" => Some(QuestionType::Calculation),
        "comprehensive" | "综合题" => Some(QuestionType::Comprehensive),
        _ => None,
    }
}

fn parse_difficulty(raw: &str) -> Result<Difficulty, String> {
    match raw.to_lowercase().as_str() {
        "" | "medium" | "中等" => Ok(Difficulty::Medium),
        "easy" | "简单" => Ok(Difficulty::Easy),
        "hard" | "困难" => Ok(Difficulty::Hard),
        _ => Err(format!("不支持的难度: {raw}")),
    }
}

fn build_answer(question_type: QuestionType, raw: &str) -> Result<Option<Value>, String> {
    match question_type {
        QuestionType::SingleChoice => Ok(if raw.is_empty() {
            None
        } else {
            Some(Value::String(raw.to_owned()))
        }),
        QuestionType::MultipleChoice => {
            let values = split_multi_choice(raw);
            Ok(if values.is_empty() {
                None
            } else {
                Some(Value::Array(
                    values.into_iter().map(Value::String).collect(),
                ))
            })
        }
        QuestionType::TrueFalse => {
            if raw.is_empty() {
                return Ok(None);
            }
            let lowered = raw.to_lowercase();
            let value = match lowered.as_str() {
                "对" | "正确" | "true" | "1" | "yes" => true,
                "错" | "错误" | "false" | "0" | "no" => false,
                _ => return Err("判断题答案必须是 对/错/true/false".to_owned()),
            };
            Ok(Some(Value::Bool(value)))
        }
        QuestionType::FillBlank => {
            let values = split_semicolon(raw);
            Ok(if values.is_empty() {
                None
            } else {
                Some(Value::Array(
                    values.into_iter().map(Value::String).collect(),
                ))
            })
        }
        QuestionType::ShortAnswer | QuestionType::Calculation | QuestionType::Comprehensive => {
            Ok(None)
        }
    }
}

fn split_multi_choice(raw: &str) -> Vec<String> {
    raw.split([';', ','])
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .collect()
}

fn split_semicolon(raw: &str) -> Vec<String> {
    raw.split(';')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .collect()
}

fn parse_pages(raw: &str) -> Result<Vec<i64>, String> {
    if raw.is_empty() {
        return Ok(Vec::new());
    }
    raw.split(',')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| {
            let page = value
                .parse::<i64>()
                .map_err(|_| "来源页码必须是逗号分隔的正整数".to_owned())?;
            if page <= 0 {
                return Err("来源页码必须是正整数".to_owned());
            }
            Ok(page)
        })
        .collect()
}
