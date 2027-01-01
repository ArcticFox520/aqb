export type JobKind =
  | 'document_parse'
  | 'ocr'
  | 'knowledge_extraction'
  | 'question_generation'
  | 'question_import'
  | 'question_export'
  | 'text_grading'
  | 'image_recognition'
  | 'image_grading'
  | 'backup'
  | 'stats_rebuild'

export type JobStatus =
  | 'pending'
  | 'running'
  | 'succeeded'
  | 'partial'
  | 'failed'
  | 'cancelled'

export type JobLogLevel = 'debug' | 'info' | 'warning' | 'error'

export interface Job {
  id: string
  kind: JobKind
  status: JobStatus
  priority: number
  result: unknown | null
  progress: number
  attempt: number
  max_attempts: number
  retry_of_job_id: string | null
  cancel_requested: boolean
  timeout_seconds: number | null
  related_entity_type: string | null
  related_entity_id: string | null
  error_code: string | null
  error_message: string | null
  created_at: number
  updated_at: number
  started_at: number | null
  finished_at: number | null
}

export interface JobLog {
  id: string
  job_id: string
  level: JobLogLevel
  message: string
  details: unknown | null
  created_at: number
}

export interface JobFilter {
  kind?: JobKind | null
  status?: JobStatus | null
  related_entity_type?: string | null
  related_entity_id?: string | null
  page?: number
  page_size?: number
}
