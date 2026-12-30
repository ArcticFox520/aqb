import { ApiError } from "./api.js";
import { el } from "./dom.js";

export const DOCUMENT_STATUS = {
  uploaded: { label: "待解析", tone: "idle" },
  queued: { label: "排队中", tone: "background" },
  parsing: { label: "解析中", tone: "active" },
  parsed: { label: "已解析", tone: "ok" },
  partially_parsed: { label: "部分成功", tone: "warn" },
  failed: { label: "失败", tone: "danger" },
  cancelled: { label: "已取消", tone: "idle" },
};

export const TASK_STATUS = {
  pending: { label: "等待执行", tone: "background" },
  running: { label: "执行中", tone: "active" },
  succeeded: { label: "成功", tone: "ok" },
  partial: { label: "部分成功", tone: "warn" },
  failed: { label: "失败", tone: "danger" },
  cancelled: { label: "已取消", tone: "idle" },
};

export const TASK_TYPES = {
  document_parse: "文档解析",
  ocr: "OCR 识别",
};

export const PAGE_STATUS = {
  pending: { label: "待解析", tone: "background" },
  succeeded: { label: "成功", tone: "ok" },
  failed: { label: "失败", tone: "danger" },
  skipped: { label: "跳过", tone: "idle" },
};

const timeFormatter = new Intl.DateTimeFormat("zh-CN", {
  year: "numeric",
  month: "2-digit",
  day: "2-digit",
  hour: "2-digit",
  minute: "2-digit",
});

export function formatTime(value) {
  if (!value) {
    return "—";
  }
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? "—" : timeFormatter.format(date);
}

export function formatBytes(value) {
  const bytes = Number(value ?? 0);
  if (!Number.isFinite(bytes) || bytes <= 0) {
    return "0 B";
  }
  if (bytes < 1024) {
    return `${Math.round(bytes)} B`;
  }
  if (bytes < 1024 * 1024) {
    return `${(bytes / 1024).toFixed(1)} KB`;
  }
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export function formatConfidence(value) {
  if (value === null || value === undefined) {
    return "—";
  }
  return `${Math.round(Number(value) * 100)}%`;
}

export function describeError(error) {
  if (error instanceof ApiError) {
    const parts = [error.message];
    if (error.requestId) {
      parts.push(`请求 ID：${error.requestId}`);
    }
    return parts.join(" · ");
  }
  return error ? String(error.message || error) : "未知错误";
}

export function statusChip(label, tone = "idle") {
  return el("span", { class: `chip chip-${tone}`, text: label });
}

export function documentStatusChip(status) {
  const entry = DOCUMENT_STATUS[status] || { label: status || "未知", tone: "idle" };
  return statusChip(entry.label, entry.tone);
}

export function taskStatusChip(status) {
  const entry = TASK_STATUS[status] || { label: status || "未知", tone: "idle" };
  return statusChip(entry.label, entry.tone);
}

export function pageStatusChip(status) {
  const entry = PAGE_STATUS[status] || { label: status || "未知", tone: "idle" };
  return statusChip(entry.label, entry.tone);
}
