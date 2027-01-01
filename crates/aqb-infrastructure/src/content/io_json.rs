use aqb_application::content::{ContentError, ExportQuestion, ImportQuestion, ImportRow};
use serde::Serialize;
use serde_json::Value;

#[derive(Serialize)]
struct ExportEnvelope<'a> {
    format: &'static str,
    format_version: u8,
    questions: &'a [ExportQuestion],
}

pub(super) fn encode(rows: &[ExportQuestion]) -> Result<Vec<u8>, ContentError> {
    let envelope = ExportEnvelope {
        format: "aqb-questions",
        format_version: 2,
        questions: rows,
    };
    serde_json::to_vec_pretty(&envelope)
        .map_err(|error| ContentError::Internal(format!("JSON 导出失败: {error}")))
}

pub(super) fn decode(bytes: &[u8]) -> Result<Vec<ImportRow>, ContentError> {
    if bytes.is_empty() {
        return Err(ContentError::Validation("导入文件为空".to_owned()));
    }
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|_| ContentError::Validation("导入文件不是有效 JSON".to_owned()))?;
    let items = match value {
        Value::Array(items) => items,
        Value::Object(mut map) => {
            let candidate = map.remove("questions").or_else(|| map.remove("items"));
            match candidate {
                Some(Value::Array(items)) => items,
                Some(_) => {
                    return Err(ContentError::Validation(
                        "JSON 题目列表必须是数组".to_owned(),
                    ));
                }
                None => {
                    return Err(ContentError::Validation("JSON 缺少题目数组".to_owned()));
                }
            }
        }
        _ => {
            return Err(ContentError::Validation(
                "JSON 导入必须是题目对象数组".to_owned(),
            ));
        }
    };
    let mut rows = Vec::with_capacity(items.len());
    for (index, item) in items.into_iter().enumerate() {
        let row = i64::try_from(index + 1).unwrap_or(i64::MAX);
        let payload =
            serde_json::from_value::<ImportQuestion>(item).map_err(|error| error.to_string());
        rows.push(ImportRow { row, payload });
    }
    Ok(rows)
}
