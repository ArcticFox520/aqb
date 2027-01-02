export interface ExportFileView {
  id: string
  job_id: string | null
  filename: string
  mime_type: string
  size_bytes: number
  sha256: string
  created_at: number
  deleted_at: number | null
}

export interface ExportFileFilter {
  include_deleted?: boolean
  page?: number
  page_size?: number
}
