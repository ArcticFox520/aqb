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
