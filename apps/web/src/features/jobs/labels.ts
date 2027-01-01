import type {
  JobKind,
  JobLogLevel,
  JobStatus,
} from '@/lib/contracts/jobs'

export const JOB_KIND_LABELS: Record<JobKind, string> = {
  document_parse: '资料解析',
  ocr: 'OCR',
  knowledge_extraction: '知识点提取',
  question_generation: '题目生成',
  question_import: '题目导入',
  question_export: '题目导出',
  text_grading: '文本阅卷',
  image_recognition: '图片识别',
  image_grading: '图片阅卷',
  backup: '备份',
  stats_rebuild: '统计重建',
}

export const JOB_STATUS_LABELS: Record<JobStatus, string> = {
  pending: '等待中',
  running: '运行中',
  succeeded: '已完成',
  partial: '部分完成',
  failed: '失败',
  cancelled: '已取消',
}

export const JOB_LOG_LEVEL_LABELS: Record<JobLogLevel, string> = {
  debug: '调试',
  info: '信息',
  warning: '警告',
  error: '错误',
}
