export interface BackupView {
  id: string
  filename: string
  backup_type: string
  status: string
  format_version: number
  size_bytes: number | null
  sha256: string | null
  includes_uploads: boolean
  includes_documents: boolean
  included_areas: string[]
  excluded_areas: string[]
  note: string | null
  error_message: string | null
  created_at: number
  completed_at: number | null
  last_restored_at: number | null
  restore_count: number
}

export interface BackupFilter {
  backup_type?: string | null
  status?: string | null
  include_deleted?: boolean
  page?: number
  page_size?: number
}

export interface CreateBackupRequest {
  include_uploads?: boolean | null
  include_documents?: boolean | null
  include_pages?: boolean | null
  include_answers?: boolean | null
  include_config?: boolean | null
  note?: string | null
}

export interface RestorePrepareResult {
  backup_id: string
  pre_restore_backup_id: string | null
  restart_required: boolean
  warnings: string[]
}

export interface RestoreStatus {
  phase: string
  backup_id: string | null
  pre_restore_backup_id: string | null
  restart_required: boolean
  warnings: string[]
  error: string | null
}

export interface BackupDownloadResult {
  filename: string
  content_base64: string | null
  saved: boolean
}
