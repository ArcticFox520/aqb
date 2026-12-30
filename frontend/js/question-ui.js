import { statusChip } from "./document-ui.js";

export const QUESTION_TYPES = [
  ["single_choice", "单选题"],
  ["multiple_choice", "多选题"],
  ["true_false", "判断题"],
  ["fill_blank", "填空题"],
  ["short_answer", "简答题"],
  ["calculation", "计算题"],
  ["comprehensive", "综合题"],
];

export const DIFFICULTIES = [
  ["easy", "简单"],
  ["medium", "中等"],
  ["hard", "困难"],
];

export const REVIEW_STATUS = {
  pending_review: { label: "待审核", tone: "warn" },
  approved: { label: "已通过", tone: "ok" },
  rejected: { label: "已驳回", tone: "danger" },
};

export const QUESTION_STATUS = {
  active: { label: "正常", tone: "ok" },
  archived: { label: "已归档", tone: "idle" },
};

const TYPE_LABELS = Object.fromEntries(QUESTION_TYPES);
const DIFFICULTY_LABELS = Object.fromEntries(DIFFICULTIES);

export function questionTypeLabel(value) {
  return TYPE_LABELS[value] || value || "未知";
}

export function difficultyLabel(value) {
  return DIFFICULTY_LABELS[value] || value || "—";
}

export function reviewStatusChip(value) {
  const entry = REVIEW_STATUS[value] || { label: value || "未知", tone: "idle" };
  return statusChip(entry.label, entry.tone);
}

export function questionStatusChip(value) {
  const entry = QUESTION_STATUS[value] || { label: value || "未知", tone: "idle" };
  return statusChip(entry.label, entry.tone);
}

export function taskTypeLabel(value) {
  return (
    {
      document_parse: "文档解析",
      ocr: "OCR 识别",
      knowledge_extraction: "知识点提取",
      question_generation: "AI 出题",
      question_import: "题目导入",
      question_export: "题目导出",
      question_import_task: "题目导入",
    }[value] ||
    value ||
    "任务"
  );
}

export function capabilityText(name, capability) {
  const raw = capability && typeof capability === "object" ? capability : {};
  const value = raw.supported;
  if (value === true) {
    return `${name}：支持`;
  }
  if (value === false) {
    return `${name}：不支持`;
  }
  return `${name}：未知`;
}

export function renderQuestionContent(question) {
  const options = Array.isArray(question.options) ? question.options : [];
  const chips = [
    statusChip(questionTypeLabel(question.type)),
    statusChip(difficultyLabel(question.difficulty)),
  ];
  const answer = question.answer_json ?? question.reference_answer;
  const children = [
    el_kv("题干", question.stem || ""),
  ];
  if (options.length) {
    children.push(
      el_block(
        "选项",
        options.map((option) => `${option.key}. ${option.text}`).join("\n"),
      ),
    );
  }
  children.push(
    el_block(
      "答案",
      answer === null || answer === undefined
        ? "—"
        : typeof answer === "string"
          ? answer
          : JSON.stringify(answer),
    ),
  );
  if (question.explanation) {
    children.push(el_block("解析", question.explanation));
  }
  return { chips, children };
}

function el_kv(label, value) {
  return {
    label,
    value,
  };
}

function el_block(label, value) {
  return el_kv(label, value);
}
