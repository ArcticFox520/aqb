export type BankStatus = 'active' | 'archived'

export type KnowledgeStatus = 'active' | 'merged' | 'archived'

export type KnowledgeOrigin = 'manual' | 'ai' | 'import'

export type QuestionType =
  | 'single_choice'
  | 'multiple_choice'
  | 'true_false'
  | 'fill_blank'
  | 'short_answer'
  | 'calculation'
  | 'comprehensive'

export type Difficulty = 'easy' | 'medium' | 'hard'

export type ReviewStatus = 'pending_review' | 'approved' | 'rejected'

export type QuestionStatus = 'active' | 'archived'

export type QuestionOrigin = 'manual' | 'import' | 'ai'

export type ChangeType = 'create' | 'edit' | 'import' | 'ai_generate' | 'restore'

export type ReviewAction = 'confirm' | 'reject'

export type ReviewFilter =
  | 'pending_review'
  | 'approved'
  | 'rejected'
  | 'all'

export type QuestionStatusFilter = 'active' | 'archived' | 'all'

export type QuestionSort =
  | 'created_at'
  | 'updated_at'
  | 'difficulty'
  | 'default_score'

export type SortOrder = 'asc' | 'desc'

export type ExportFormat = 'json' | 'xlsx'

export interface List<T> {
  items: T[]
  total: number
}

export interface Page<T> {
  items: T[]
  total: number
  page: number
  page_size: number
}

export interface QuestionBank {
  id: string
  name: string
  description: string | null
  sort_order: number
  status: BankStatus
  revision: number
  created_at: number
  updated_at: number
  deleted_at: number | null
}

export interface Category {
  id: string
  bank_id: string
  parent_id: string | null
  name: string
  description: string | null
  sort_order: number
  revision: number
  created_at: number
  updated_at: number
  deleted_at: number | null
}

export interface KnowledgePoint {
  id: string
  bank_id: string
  parent_id: string | null
  name: string
  description: string | null
  origin: KnowledgeOrigin
  source_ai_job_id: string | null
  source_document_id: string | null
  source_page_numbers: number[]
  source_snapshot: unknown | null
  source_excerpt: string | null
  status: KnowledgeStatus
  merged_into_id: string | null
  sort_order: number
  revision: number
  created_at: number
  updated_at: number
  deleted_at: number | null
}

export interface QuestionTag {
  id: string
  name: string
  revision: number
  created_at: number
  updated_at: number
  deleted_at: number | null
}

export interface QuestionOption {
  key: string
  text: string
}

export interface ScoringPoint {
  point: string
  score: number
  description: string | null
}

export interface NamedRef {
  id: string
  name: string
}

export interface QuestionSourceSnapshot {
  document_id: string
  title: string
  original_filename: string
  page_numbers: number[]
}

export interface QuestionSource {
  document_id: string | null
  page_numbers: number[]
  snapshot: QuestionSourceSnapshot | null
  excerpt: string | null
}

export interface QuestionKnowledgePoint {
  id: string
  name: string
  is_primary: boolean
}

export interface Question {
  id: string
  bank_id: string
  category_id: string | null
  type: QuestionType
  stem: string
  options: QuestionOption[]
  answer_json: unknown | null
  reference_answer: string | null
  explanation: string | null
  difficulty: Difficulty
  default_score: number
  scoring_rubric: ScoringPoint[]
  review_status: ReviewStatus
  status: QuestionStatus
  created_via: QuestionOrigin
  ai_generated: boolean
  ai_generation_job_id: string | null
  source: QuestionSource
  knowledge_points: QuestionKnowledgePoint[]
  tags: NamedRef[]
  current_version_no: number
  revision: number
  reviewed_at: number | null
  rejected_reason: string | null
  created_at: number
  updated_at: number
  deleted_at: number | null
}

export interface QuestionVersionSnapshot {
  snapshot_version: number
  bank_id: string
  category_id: string | null
  type: QuestionType
  stem: string
  options: QuestionOption[]
  answer_json: unknown | null
  reference_answer: string | null
  explanation: string | null
  difficulty: Difficulty
  default_score: number
  scoring_rubric: ScoringPoint[]
  knowledge_points: QuestionKnowledgePoint[]
  tags: NamedRef[]
  source: QuestionSource
}

export interface QuestionVersion {
  id: string
  question_id: string
  version_no: number
  snapshot: QuestionVersionSnapshot
  snapshot_version: number
  change_type: ChangeType
  change_note: string | null
  created_at: number
}

export interface QuestionReviewEvent {
  id: string
  question_id: string
  action: ReviewAction
  from_status: ReviewStatus
  to_status: ReviewStatus
  reason: string | null
  created_at: number
}

export interface CategoryFilter {
  bank_id?: string | null
  parent_id?: string | null
}

export interface KnowledgePointFilter {
  bank_id?: string | null
  parent_id?: string | null
  status?: KnowledgeStatus | null
  document_id?: string | null
  q?: string | null
  include_deleted?: boolean
}

export interface QuestionFilter {
  bank_id?: string | null
  category_id?: string | null
  include_subcategories?: boolean
  knowledge_point_id?: string | null
  tag_id?: string | null
  type?: QuestionType | null
  difficulty?: Difficulty | null
  review_status?: ReviewFilter | null
  status?: QuestionStatusFilter | null
  include_deleted?: boolean
  created_via?: QuestionOrigin | null
  ai_generated?: boolean | null
  source_document_id?: string | null
  q?: string | null
  from?: number | null
  to?: number | null
  sort?: QuestionSort
  order?: SortOrder
  page?: number
  page_size?: number
}

export interface CreateBank {
  name: string
  description?: string | null
  sort_order?: number
}

export interface UpdateBank {
  expected_revision: number
  name: string
  description?: string | null
  sort_order?: number
  status: BankStatus
}

export interface CreateCategory {
  bank_id: string
  parent_id?: string | null
  name: string
  description?: string | null
  sort_order?: number
}

export interface UpdateCategory {
  expected_revision: number
  name: string
  description?: string | null
  sort_order?: number
  parent_id?: string | null
}

export interface CreateKnowledgePoint {
  bank_id: string
  parent_id?: string | null
  name: string
  description?: string | null
  sort_order?: number
}

export interface UpdateKnowledgePoint {
  expected_revision: number
  name: string
  description?: string | null
  sort_order?: number
  parent_id?: string | null
}

export interface MergeKnowledgePoints {
  target_id: string
  source_expected_revision: number
  target_expected_revision: number
}

export interface CreateTag {
  name: string
}

export interface UpdateTag {
  expected_revision: number
  name: string
}

export interface CreateQuestion {
  bank_id: string
  category_id?: string | null
  type: QuestionType
  stem: string
  options?: QuestionOption[]
  answer_json?: unknown | null
  reference_answer?: string | null
  explanation?: string | null
  difficulty?: Difficulty
  default_score?: number
  scoring_rubric?: ScoringPoint[]
  knowledge_point_ids?: string[]
  primary_knowledge_point_id?: string | null
  tag_ids?: string[]
  source_document_id?: string | null
  source_page_numbers?: number[]
  source_excerpt?: string | null
}

export interface UpdateQuestion {
  expected_revision: number
  category_id: string | null
  type: QuestionType
  stem: string
  options: QuestionOption[]
  answer_json: unknown | null
  reference_answer: string | null
  explanation: string | null
  difficulty: Difficulty
  default_score: number
  scoring_rubric: ScoringPoint[]
  knowledge_point_ids: string[]
  primary_knowledge_point_id: string | null
  tag_ids: string[]
  change_note?: string | null
}

export interface ReviewQuestion {
  expected_revision: number
  action: ReviewAction
  reason?: string | null
}

export interface RevisionRequest {
  expected_revision: number
}

export interface ImportQuestions {
  bank_id: string
  filename: string
  content_base64: string
}

export interface ImportRowError {
  row: number
  message: string
}

export interface ImportReport {
  imported: number
  failed: number
  errors: ImportRowError[]
}

export interface ExportQuestions {
  format: ExportFormat
  filter?: QuestionFilter
}

export interface ExportFile {
  filename: string
  mime_type: string
  content_base64: string
}

export interface DeleteResult {
  deleted: boolean
}
