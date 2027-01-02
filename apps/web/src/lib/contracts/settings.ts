import type { ReviewSummary } from './learning'
import type { StatsStateView } from './statistics'

export interface LearningSettings {
  review_include_exams: boolean
  exam_auto_submit_on_timeout: boolean
  stats_timezone: string
  stats_subjective_correct_ratio: number
}

export type UpdateLearningSettingsRequest = LearningSettings

export interface LearningSettingsView {
  settings: LearningSettings
  sm2_policy: ReviewSummary['policy']
  stats_state: StatsStateView
}

export interface SettingEntry {
  key: string
  value: unknown
  category: string
  description?: string | null
  version: number
  updated_at: number
}

export interface SettingsReadOnly {
  sm2_policy: ReviewSummary['policy']
  stats_state: StatsStateView
  schema_version: number
  entry_mode: string
  security_mode: string
}

export interface SettingsView {
  entries: SettingEntry[]
  read_only: SettingsReadOnly
}

export interface UpdateSettingRequest {
  value: unknown
  expected_version: number
}

export interface SettingChange {
  key: string
  value: unknown
  expected_version: number
}

export interface BatchUpdateSettingsRequest {
  changes: SettingChange[]
}

export interface SettingsAuditEntry {
  id: string
  setting_key: string
  old_value?: unknown
  new_value: unknown
  actor: string
  version: number
  created_at: number
}

export interface SettingsAuditQuery {
  key?: string
  page?: number
  page_size?: number
}
