import type { Page, PracticeSessionDetail } from './learning'

export interface ExamQuestionInput {
  question_id: string
  score: number
}

export interface ExamGroupInput {
  count: number
  score_each: number
  bank_ids?: string[]
  category_ids?: string[]
  knowledge_point_ids?: string[]
  types?: string[]
  difficulties?: string[]
}

export interface CreateExamRequest {
  title: string
  description?: string | null
  duration_minutes: number
  total_score?: number | null
  publish?: boolean | null
  questions?: ExamQuestionInput[]
  groups?: ExamGroupInput[]
  bank_ids?: string[]
  random_seed?: number | null
}

export type UpdateExamRequest = CreateExamRequest

export interface ExamQuestionView {
  order_no: number
  question_id: string
  question_version_id: string
  score: number
  stem: string
  question_type: string
  difficulty: string
  options: Array<{ key: string; text: string }>
  knowledge_points: Array<{ id: string; name: string; is_primary: boolean }>
}

export interface ExamSummary {
  id: string
  title: string
  description: string | null
  status: string
  assembly_mode: string
  duration_minutes: number
  total_score: number
  question_count: number
  bank_ids: string[]
  has_attempts: boolean
  created_at: number
  updated_at: number
}

export interface ExamAttemptSummary {
  id: string
  exam_id: string
  session_id: string
  status: string
  submit_reason: string | null
  started_at: number
  deadline_at: number
  submitted_at: number | null
  duration_ms: number | null
  max_score: number
  raw_score: number | null
  confirmed_score: number | null
  confirmed_at: number | null
  pending_count: number
  failed_count: number
  rejected_count: number
  confirmed_count: number
  question_count: number
  created_at: number
  updated_at: number
}

export interface ExamDetail {
  id: string
  title: string
  description: string | null
  status: string
  assembly_mode: string
  duration_minutes: number
  total_score: number
  question_count: number
  bank_ids: string[]
  assembly_config: unknown
  questions: ExamQuestionView[]
  attempts: ExamAttemptSummary[]
  created_at: number
  updated_at: number
}

export interface CreateExamResult {
  exam: ExamDetail
  created: boolean
}

export interface ExamFilter {
  status?: string | null
  page?: number
  page_size?: number
}

export interface StartExamRequest {
  shuffle_questions?: boolean
  random_seed?: number | null
}

export interface StartExamResult {
  attempt: ExamAttemptSummary
  session: PracticeSessionDetail
  created: boolean
}

export interface ExamAttemptDetail {
  attempt: ExamAttemptSummary
  session: PracticeSessionDetail
  revealed: boolean
}

export interface ExamAttemptFilter {
  exam_id?: string | null
  status?: string | null
  page?: number
  page_size?: number
}

export interface SubmitExamResult {
  attempt: ExamAttemptSummary
  session: PracticeSessionDetail
  submitted: Array<{
    answer_id: string
    question_id: string
    grading_status: string
    final_score: number | null
    failure_code: string | null
  }>
  summary: import('./learning').PracticeSummary
}

export interface ExamAttemptPage extends Page<ExamAttemptSummary> {}
