export interface StatsQuery {
  from_date?: string | null
  to_date?: string | null
  bank_id?: string | null
  question_type?: string | null
  knowledge_point_id?: string | null
}

export interface StatsTrendsQuery extends StatsQuery {
  granularity?: string | null
}

export interface StatsBreakdownItem {
  key: string
  label: string | null
  answer_count: number
  correct_count: number
  wrong_count: number
  accuracy: number
}

export interface StatsOverview {
  from_date: string | null
  to_date: string | null
  answer_count: number
  correct_count: number
  wrong_count: number
  accuracy: number
  attempt_count: number
  confirmed_score_sum: number
  max_score_sum: number
  score_rate: number
  practice_session_count: number
  review_session_count: number
  exam_count: number
  review_count: number
  study_duration_ms: number
  by_type: StatsBreakdownItem[]
}

export interface StatsTrendPoint {
  date: string
  answer_count: number
  correct_count: number
  wrong_count: number
  accuracy: number
  attempt_count: number
  confirmed_score_sum: number
  max_score_sum: number
  practice_session_count: number
  review_session_count: number
  exam_count: number
  review_count: number
  study_duration_ms: number
  by_type: StatsBreakdownItem[]
}

export interface StatsTrends {
  granularity: string
  from_date: string
  to_date: string
  points: StatsTrendPoint[]
}

export interface StatsKnowledgePoints {
  items: StatsBreakdownItem[]
}

export interface StatsMistakeDistribution {
  total: number
  unmastered: number
  mastered: number
  by_type: StatsBreakdownItem[]
  by_bank: StatsBreakdownItem[]
}

export interface StatsStateView {
  timezone: string
  subjective_correct_ratio: number
  caliber_version: number
  rebuilt_at: number
}

export interface StatsRebuildResult {
  rows: number
  state: StatsStateView
}
