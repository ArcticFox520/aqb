import type { QuestionVersionSnapshot, ScoringPoint } from './content'

export interface Page<T> {
  items: T[]
  total: number
  page: number
  page_size: number
}

export interface PracticeSelectionRequest {
  mode: string
  bank_id?: string | null
  category_ids?: string[]
  knowledge_point_ids?: string[]
  types?: string[]
  difficulties?: string[]
  count?: number
  question_ids?: string[]
  random_seed?: number | null
}

export interface CreatePracticeRequest extends PracticeSelectionRequest {
  title?: string | null
}

export interface PracticePreviewQuestion {
  question_id: string
  question_type: string
  difficulty: string
  bank_id: string
  score: number
}

export interface PracticePreview {
  valid: boolean
  mode: string
  available: number
  requested: number
  selected_count: number
  missing_question_ids: string[]
  shortage: boolean
  random_seed: number | null
  questions: PracticePreviewQuestion[]
}

export interface PracticeSummary {
  question_count: number
  submitted_count: number
  confirmed_count: number
  pending_count: number
  failed_count: number
  attempt_count: number
  confirmed_score: number
  confirmed_max_score: number
}

export interface CropRect {
  x: number
  y: number
  width: number
  height: number
}

export interface CompressOptions {
  max_side?: number | null
  quality?: number | null
}

export interface AttachmentView {
  id: string
  answer_id: string
  sort_order: number
  original_filename: string
  mime_type: string
  size_bytes: number
  width: number | null
  height: number | null
  rotation_degrees: number
  crop: CropRect | null
  compress: CompressOptions | null
  recognition_status: string
  ocr_text: string | null
  ocr_confidence: number | null
  recognition_source: string | null
  recognition_job_id: string | null
  has_processed: boolean
  created_at: number
  updated_at: number
}

export interface AnswerView {
  id: string
  question_id: string
  question_version_id: string
  attempt_no: number
  submission_status: string
  grading_status: string
  answer_mode: string
  answer_text: string | null
  answer_json: unknown
  recognition_status: string
  recognized_text: string | null
  recognition_job_id: string | null
  grading_job_id: string | null
  is_latest: boolean
  time_spent_ms: number | null
  submitted_at: number | null
  created_at: number
  updated_at: number
  attachments: AttachmentView[]
}

export interface QuestionReveal {
  answer_json: unknown
  reference_answer: string | null
  explanation: string | null
  scoring_rubric: ScoringPoint[]
  final_score: number | null
  max_score: number | null
}

export interface PracticeSessionQuestion {
  index: number
  question_id: string
  question_version_id: string
  version_no: number
  score: number
  question_type: string
  stem: string
  options: Array<{ key: string; text: string }>
  difficulty: string
  user: AnswerView | null
  reveal: QuestionReveal | null
}

export interface PracticeSessionDetail {
  id: string
  session_type: string
  mode: string
  title: string | null
  bank_id: string | null
  exam_id: string | null
  status: string
  question_count: number
  current_index: number
  started_at: number
  last_activity_at: number
  paused_at: number | null
  finished_at: number | null
  active_duration_ms: number
  active_since: number | null
  created_at: number
  updated_at: number
  summary: PracticeSummary
  questions: PracticeSessionQuestion[]
}

export interface PracticeSessionSummary {
  id: string
  session_type: string
  mode: string
  title: string | null
  bank_id: string | null
  exam_id: string | null
  status: string
  question_count: number
  started_at: number
  finished_at: number | null
  summary: PracticeSummary
}

export interface CreatePracticeResult {
  session: PracticeSessionDetail
  created: boolean
}

export interface SaveAnswerRequest {
  question_id: string
  answer_mode: string
  answer_text: string | null
  answer_json: unknown
  time_spent_ms: number | null
}

export interface SubmitPracticeRequest {
  question_ids?: string[]
}

export interface SubmittedAnswerView {
  answer_id: string
  question_id: string
  grading_status: string
  final_score: number | null
  failure_code: string | null
}

export interface SubmitPracticeResult {
  submitted: SubmittedAnswerView[]
  summary: PracticeSummary
}

export interface FinishPracticeRequest {
  auto_submit?: boolean
}

export interface PracticeSessionFilter {
  session_type?: string | null
  status?: string | null
  bank_id?: string | null
  exam_id?: string | null
  page?: number
  page_size?: number
}

export interface AttachmentUpload {
  filename: string
  content_base64: string
}

export interface UploadAttachmentsRequest {
  attachments: AttachmentUpload[]
}

export interface AnswerAttachmentsResult {
  answer_id: string
  attachments: AttachmentView[]
}

export interface ProcessAttachmentRequest {
  rotation_degrees?: number
  crop?: CropRect | null
  compress?: CompressOptions | null
}

export interface ReorderAttachmentsRequest {
  attachment_ids: string[]
}

export interface AttachmentContent {
  mime_type: string
  content_base64: string
}

export interface TriggerRecognitionRequest {
  attachment_ids?: string[] | null
  method?: string | null
}

export interface TriggerRecognitionResult {
  job_id: string
  recognition_status: string
  attachment_ids: string[]
}

export interface ConfirmRecognitionRequest {
  text: string
}

export interface RecognitionConfirmResult {
  answer_id: string
  recognition_status: string
  answer_text: string
  recognition_confirmed_at: number
}

export interface RecognitionCapabilities {
  ocr_available: boolean
  ocr_message: string | null
  vision_available: boolean
  vision_message: string | null
}

export interface GradingFilter {
  status?: string | null
  method?: string | null
  session_id?: string | null
  session_type?: string | null
  exam_id?: string | null
  question_id?: string | null
  page?: number
  page_size?: number
}

export interface GradingListItem {
  grading_id: string | null
  answer_id: string
  question_id: string
  session_id: string
  session_type: string
  exam_id: string | null
  method: string | null
  status: string
  raw_score: number | null
  final_score: number | null
  max_score: number | null
  failure_code: string | null
  failure_message: string | null
  grading_job_id: string | null
  updated_at: number
}

export interface GradingAttachmentView {
  id: string
  original_filename: string
  mime_type: string
  size_bytes: number
  width: number | null
  height: number | null
  rotation_degrees: number
  recognition_status: string
  sort_order: number
}

export interface GradingAdjustmentView {
  id: string
  sequence: number
  before_score: number
  after_score: number
  reason: string
  adjusted_at: number
}

export interface GradingDetail {
  id: string
  answer_id: string
  question_id: string
  question_version_id: string
  session_id: string
  session_type: string
  exam_id: string | null
  attempt_no: number
  is_current: boolean
  method: string
  status: string
  raw_score: number | null
  final_score: number | null
  max_score: number
  scoring_points: unknown
  reason: string | null
  loss_reason: string | null
  reference_answer: string | null
  suggestions: string | null
  confidence: number | null
  provider_id: string | null
  model_id: string | null
  provider_name: string | null
  model_name: string | null
  job_id: string | null
  decision_version: number
  confirmed_at: number | null
  rejected_at: number | null
  reject_reason: string | null
  failure_code: string | null
  failure_message: string | null
  created_at: number
  updated_at: number
  answer: AnswerView
  question: QuestionVersionSnapshot
  attachments: GradingAttachmentView[]
  adjustments: GradingAdjustmentView[]
}

export interface AdjustGradingRequest {
  score: number
  reason: string
}

export interface RejectGradingRequest {
  reason: string
}

export interface BatchConfirmRequest {
  grading_ids: string[]
}

export interface BatchConfirmFailure {
  grading_id: string
  message: string
}

export interface BatchConfirmResult {
  succeeded: string[]
  failed: BatchConfirmFailure[]
}

export interface GradingActionResult {
  grading_id: string
  answer_id: string
  status: string
  final_score: number | null
  max_score: number
  decision_version: number
  review_eligible: boolean
  confirmed_at: number | null
}

export interface RegradeGradingResult {
  grading_id: string
  answer_id: string
  job_id: string
  grading_status: string
  superseded_grading_id: string
}

export interface MistakeFilter {
  mastered?: boolean | null
  bank_id?: string | null
  question_type?: string | null
  page?: number
  page_size?: number
}

export interface MistakeItem {
  id: string
  question_id: string
  question_version_id: string | null
  stem: string
  question_type: string
  difficulty: string
  bank_id: string
  wrong_count: number
  first_wrong_at: number
  last_wrong_at: number
  last_answer_id: string | null
  last_grading_id: string | null
  last_session_id: string | null
  user_note: string | null
  mastered: boolean
  mastered_at: number | null
  created_at: number
  updated_at: number
}

export interface UpdateMistakeRequest {
  mastered?: boolean | null
  note?: string | null
}

export interface FavoriteFilter {
  bank_id?: string | null
  question_type?: string | null
  question_id?: string | null
  page?: number
  page_size?: number
}

export interface FavoriteItem {
  id: string
  question_id: string
  question_version_id: string
  stem: string
  question_type: string
  difficulty: string
  bank_id: string
  note: string | null
  created_at: number
  updated_at: number
}

export interface CreateFavoriteRequest {
  question_id: string
  note?: string | null
}

export interface UpdateFavoriteRequest {
  note?: string | null
}

export interface ReviewFilter {
  status?: string | null
  due_before?: number | null
  due_after?: number | null
  due_only?: boolean | null
  exclude_paused?: boolean | null
  mastery_level?: number | null
  knowledge_point_id?: string | null
  question_id?: string | null
  bank_id?: string | null
  page?: number
  page_size?: number
}

export interface ReviewItem {
  id: string
  question_id: string
  question_version_id: string | null
  stem: string
  question_type: string
  difficulty: string
  bank_id: string
  due_at: number
  interval_days: number
  ease_factor: number
  repetitions: number
  lapses: number
  mastery_level: number
  last_reviewed_at: number | null
  last_quality: number | null
  last_answer_id: string | null
  last_grading_id: string | null
  status: string
  manual_mastered: boolean
  manual_mastered_at: number | null
  created_at: number
  updated_at: number
}

export interface Sm2Policy {
  initial_interval_days: number
  ease_default: number
  min_ease: number
  mastered_interval_days: number
}

export interface ReviewSummary {
  due_now: number
  due_today: number
  overdue: number
  next_due_at: number | null
  active_count: number
  paused_count: number
  mastered_count: number
  policy: Sm2Policy
  include_exams: boolean
  timezone: string
}

export interface ReviewEventView {
  id: string
  schedule_id: string
  question_id: string
  question_version_id: string | null
  answer_id: string | null
  grading_id: string | null
  event_kind: string
  event_key: string
  quality: number | null
  interval_before: number | null
  ease_before: number | null
  repetitions_before: number | null
  lapses_before: number | null
  mastery_before: number | null
  status_before: string | null
  interval_after: number
  ease_after: number
  repetitions_after: number
  lapses_after: number
  mastery_after: number
  status_after: string
  due_after: number
  created_at: number
}

export interface ReviewEventFilter {
  schedules?: string[]
  question_id?: string | null
  from_date?: string | null
  to_date?: string | null
  page?: number
  page_size?: number
}

export interface ReviewDetail {
  review: ReviewItem
  events: ReviewEventView[]
}

export interface CreateReviewSessionRequest {
  mode: string
  question_ids?: string[]
  knowledge_point_ids?: string[]
  limit?: number
  include_overdue?: boolean
}

export interface ReviewSessionResult {
  session: PracticeSessionDetail
  created: boolean
}
