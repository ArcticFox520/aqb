import type {
  DocumentPageStatus,
  DocumentStatus,
  ExtractionMethod,
} from '@/lib/contracts/documents'

export const DOCUMENT_STATUS_LABELS: Record<DocumentStatus, string> = {
  uploaded: '已上传',
  queued: '排队中',
  parsing: '解析中',
  parsed: '已解析',
  partially_parsed: '部分解析',
  failed: '失败',
  cancelled: '已取消',
}

export const DOCUMENT_PAGE_STATUS_LABELS: Record<
  DocumentPageStatus,
  string
> = {
  pending: '等待中',
  succeeded: '已完成',
  failed: '失败',
  skipped: '已跳过',
}

export const EXTRACTION_METHOD_LABELS: Record<ExtractionMethod, string> = {
  text: '文本',
  ocr: 'OCR',
}
