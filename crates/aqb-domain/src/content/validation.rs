use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationError {
    pub message: String,
}

impl ValidationError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for ValidationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ValidationError {}

pub fn normalize_name(raw: &str, field: &str) -> Result<String, ValidationError> {
    normalize_required_text(raw, field, 200)
}

pub fn normalize_tag_name(raw: &str) -> Result<String, ValidationError> {
    normalize_required_text(raw, "标签名称", 100)
}

pub fn normalize_optional_text(
    value: Option<&str>,
    field: &str,
    max_chars: usize,
) -> Result<Option<String>, ValidationError> {
    let Some(raw) = value else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > max_chars {
        return Err(ValidationError::new(format!(
            "{field}不能超过 {max_chars} 个字符"
        )));
    }
    Ok(Some(trimmed.to_owned()))
}

pub(crate) fn normalize_required_text(
    raw: &str,
    field: &str,
    max_chars: usize,
) -> Result<String, ValidationError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ValidationError::new(format!("{field}不能为空")));
    }
    if trimmed.chars().count() > max_chars {
        return Err(ValidationError::new(format!(
            "{field}不能超过 {max_chars} 个字符"
        )));
    }
    Ok(trimmed.to_owned())
}
