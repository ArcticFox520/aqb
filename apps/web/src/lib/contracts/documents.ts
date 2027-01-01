export type DocumentStatus =
  | 'uploaded'
  | 'queued'
  | 'parsing'
  | 'parsed'
  | 'partially_parsed'
  | 'failed'
  | 'cancelled'

export type DocumentPageStatus = 'pending' | 'succeeded' | 'failed' | 'skipped'

export type ExtractionMethod = 'text' | 'ocr'

export interface Document {
  id: string
  bank_id: string | null
  title: string
  original_filename: string
  file_ext: string
  mime_type: string
  size_bytes: number
  sha256: string
  status: DocumentStatus
  page_count: number
  parsed_page_count: number
  ocr_page_count: number
  chunk_count: number
  parse_config: unknown | null
  error_message: string | null
  latest_job_id: string | null
  parse_started_at: number | null
  parse_finished_at: number | null
  created_at: number
  updated_at: number
  deleted_at: number | null
}

export interface DocumentPage {
  page_no: number
  status: DocumentPageStatus
  extraction_method: ExtractionMethod | null
  ocr_confidence: number | null
  width: number | null
  height: number | null
  char_count: number
  error_message: string | null
  has_image: boolean
  created_at: number
  updated_at: number
}

export interface DocumentPageDetail {
  page_no: number
  status: DocumentPageStatus
  extraction_method: ExtractionMethod | null
  text: string | null
  ocr_confidence: number | null
  width: number | null
  height: number | null
  char_count: number
  error_message: string | null
  image_base64: string | null
  image_mime_type: string | null
  created_at: number
  updated_at: number
}

export interface EngineStatus {
  available: boolean
  version: string | null
  message: string | null
}

export interface DocumentLimits {
  max_file_bytes: number
  max_image_bytes: number
  max_request_bytes: number
  max_pages: number
  max_page_text_chars: number
  chunk_max_chars: number
  text_threshold_chars: number
  max_image_side: number
  max_image_pixels: number
  pdf_dpi: number
  command_timeout_seconds: number
  default_ocr_languages: string
}

export interface DocumentCapabilities {
  poppler: EngineStatus
  tesseract: EngineStatus
  ocr_languages: string[]
  limits: DocumentLimits
}

export interface DocumentFilter {
  status?: DocumentStatus | null
  bank_id?: string | null
  q?: string | null
  include_deleted?: boolean
  page?: number
  page_size?: number
}

export interface CreateDocument {
  filename: string
  content_base64: string
  title?: string | null
  bank_id?: string | null
  auto_parse?: boolean
}

export interface DocumentParseRequest {
  force?: boolean
  force_ocr?: boolean
  ocr_languages?: string | null
}

export interface DocumentOcrRequest {
  force?: boolean
  ocr_languages?: string | null
}

export interface DocumentJob {
  job_id: string
}
