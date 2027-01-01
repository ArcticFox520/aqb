use aqb_application::ai::{
    AiMessage, AiPromptBuilder, GenerationPromptInput, ImageGradingPrompt, ImageRecognitionPrompt,
    KnowledgeExtractionPrompt, TextGradingPrompt,
};
use aqb_domain::content::QuestionVersionSnapshot;
use serde_json::Value;

#[derive(Debug, Clone, Default)]
pub struct DefaultPromptBuilder;

impl AiPromptBuilder for DefaultPromptBuilder {
    fn knowledge_extraction_messages(&self, prompt: &KnowledgeExtractionPrompt) -> Vec<AiMessage> {
        let pages =
            serde_json::to_string(&prompt.chunk.page_numbers).unwrap_or_else(|_| "[]".into());
        let instructions = prompt
            .instructions
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("无");
        vec![
            AiMessage::system(
                "你是一名严谨的学习资料知识点提取助手。只输出一个 JSON 对象，不要输出解释或 Markdown。\
                 格式为 {\"knowledge_points\":[{\"name\":\"...\",\"description\":\"...\",\"page_numbers\":[1],\"source_excerpt\":\"...\"}]}。\
                 page_numbers 必须来自资料分块标注的页码；没有可提取内容时输出 {\"knowledge_points\":[]}。",
            ),
            AiMessage::user(format!(
                "page_numbers: {pages}\ninstructions: {instructions}\nchunk:\n{}",
                prompt.chunk.text
            )),
        ]
    }

    fn generation_messages(&self, input: &GenerationPromptInput) -> Vec<AiMessage> {
        let question_types =
            serde_json::to_string(&input.question_types).unwrap_or_else(|_| "[]".into());
        let allowed_pages =
            serde_json::to_string(&input.allowed_pages).unwrap_or_else(|_| "[]".into());
        let allowed_knowledge_point_ids = serde_json::to_string(&input.allowed_knowledge_point_ids)
            .unwrap_or_else(|_| "[]".into());
        let instructions = input
            .instructions
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("无");
        vec![
            AiMessage::system(
                "你是一名严谨的题目生成助手。只输出一个 JSON 对象，不要输出解释或 Markdown。\
                 格式为 {\"questions\":[{\"type\":\"single_choice\",\"stem\":\"...\",\"options\":[{\"key\":\"A\",\"text\":\"...\"}],\
                 \"answer_json\":\"A\",\"reference_answer\":null,\"explanation\":\"...\",\"difficulty\":\"medium\",\
                 \"default_score\":1.0,\"scoring_rubric\":[],\"knowledge_point_ids\":[],\"page_numbers\":[1],\
                 \"source_excerpt\":\"...\"}]}。\
                 只能使用 allowed_pages 中的页码与 allowed_knowledge_point_ids 中的知识点 ID；\
                 没有允许的知识点时 knowledge_point_ids 必须为 []。不要编造页码或知识点。",
            ),
            AiMessage::user(format!(
                "count: {}\nquestion_types: {question_types}\ndifficulty: {}\nallowed_pages: {allowed_pages}\n\
                 allowed_knowledge_point_ids: {allowed_knowledge_point_ids}\ninstructions: {instructions}\n\
                 truncated: {}\nsource:\n{}",
                input.count,
                input.difficulty,
                input.truncated,
                input.source_text
            )),
        ]
    }

    fn text_grading_messages(&self, prompt: &TextGradingPrompt) -> Vec<AiMessage> {
        let question = grading_question(&prompt.question);
        vec![
            AiMessage::system(
                "你是一名严谨的阅卷助手。只输出一个 JSON 对象，不要输出解释或 Markdown。\
                 格式为 {\"score\":0,\"reason\":\"...\",\"scoring_points\":[{\"point\":\"...\",\"score\":0,\"reason\":\"...\"}],\
                 \"loss_reason\":\"...\",\"suggestions\":\"...\",\"confidence\":0.0}。\
                 score 必须在 0 到 max_score 之间；必须基于题目、标准答案、评分标准和学生答案评分；\
                 无法确定时降低 confidence，不要编造内容。",
            ),
            AiMessage::user(format!(
                "max_score: {}\nquestion: {}\nstudent_answer:\n{}",
                prompt.max_score, question, prompt.answer_text
            )),
        ]
    }

    fn image_grading_messages(&self, prompt: &ImageGradingPrompt) -> Vec<AiMessage> {
        let question = grading_question(&prompt.question);
        vec![
            AiMessage::system(
                "你是一名严谨的阅卷助手。只输出一个 JSON 对象，不要输出解释或 Markdown。\
                 格式为 {\"score\":0,\"reason\":\"...\",\"scoring_points\":[{\"point\":\"...\",\"score\":0,\"reason\":\"...\"}],\
                 \"loss_reason\":\"...\",\"suggestions\":\"...\",\"confidence\":0.0}。\
                 score 必须在 0 到 max_score 之间；必须结合题目、标准答案、评分标准、学生文本和图片内容评分；\
                 图片无法辨认时降低 confidence，不要编造内容。",
            ),
            AiMessage::user_with_images(
                format!(
                    "max_score: {}\nquestion: {}\nstudent_answer:\n{}",
                    prompt.max_score, question, prompt.answer_text
                ),
                prompt.images.clone(),
            ),
        ]
    }

    fn image_recognition_messages(&self, prompt: &ImageRecognitionPrompt) -> Vec<AiMessage> {
        vec![
            AiMessage::system(
                "你是一名 OCR 转写助手。只转写图片中可见文字，不解答题目，不补充图片中没有的内容。\
                 只输出一个 JSON 对象，格式为 {\"text\":\"...\"}；没有可辨认文字时输出 {\"text\":\"\"}。",
            ),
            AiMessage::user_with_images(
                "请转写这些图片中的全部文字：",
                prompt.images.clone(),
            ),
        ]
    }

    fn parse_json_object(&self, raw: &str) -> Result<Value, String> {
        parse_json_object_text(raw)
    }
}

fn grading_question(question: &QuestionVersionSnapshot) -> Value {
    serde_json::json!({
        "type": question.question_type.as_str(),
        "stem": &question.stem,
        "options": &question.options,
        "answer_json": &question.answer_json,
        "reference_answer": &question.reference_answer,
        "scoring_rubric": &question.scoring_rubric,
    })
}

pub(crate) fn parse_json_object_text(raw: &str) -> Result<Value, String> {
    let cleaned = raw
        .trim_start_matches(|character: char| character == '\u{feff}' || character.is_whitespace())
        .trim_end();
    let cleaned = strip_code_fences(cleaned).unwrap_or(cleaned).trim();
    if cleaned.is_empty() {
        return Err("JSON 内容为空".to_owned());
    }
    match serde_json::from_str::<Value>(cleaned) {
        Ok(Value::Object(object)) => return Ok(Value::Object(object)),
        Ok(_) => return Err("JSON 必须是对象".to_owned()),
        Err(_) => {}
    }
    if cleaned.starts_with('[') {
        return Err("JSON 必须是对象".to_owned());
    }
    let Some(start) = cleaned.find('{') else {
        return Err("找不到 JSON 对象".to_owned());
    };
    let Some(end) = matching_brace_end(cleaned, start) else {
        return Err("JSON 对象缺少闭合括号".to_owned());
    };
    let suffix = cleaned[end + 1..].trim();
    if !suffix.is_empty() && suffix != "```" {
        return Err("JSON 对象后存在多余内容".to_owned());
    }
    match serde_json::from_str::<Value>(&cleaned[start..=end]) {
        Ok(Value::Object(object)) => Ok(Value::Object(object)),
        Ok(_) => Err("JSON 必须是对象".to_owned()),
        Err(_) => Err("JSON 解析失败".to_owned()),
    }
}

fn strip_code_fences(input: &str) -> Option<&str> {
    let rest = input.strip_prefix("```")?;
    let (_, body) = rest.split_once('\n')?;
    let body = body.trim_end();
    let body = body.strip_suffix("```")?;
    Some(body.trim())
}

fn matching_brace_end(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut depth = 0_usize;
    let mut in_string = false;
    let mut escaped = false;
    for (index, byte) in bytes.iter().enumerate().skip(start) {
        if in_string {
            if escaped {
                escaped = false;
            } else if *byte == b'\\' {
                escaped = true;
            } else if *byte == b'"' {
                in_string = false;
            }
            continue;
        }
        match *byte {
            b'"' => in_string = true,
            b'{' => depth += 1,
            b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}
