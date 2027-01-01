import type { Difficulty, QuestionType, ReviewStatus } from './content'
import type { Job } from './jobs'

export type AiTestStatus = 'ok' | 'failed'

export type AiProbeStatus = 'ok' | 'partial' | 'failed'

export type AiUsageStatus = 'success' | 'error' | 'timeout' | 'cancelled'

export type AiCapabilityKind = 'structured_output' | 'json_mode' | 'vision'

export type AiCapabilitySource = 'probe' | 'manual' | 'default'

export type AiPurpose = 'knowledge_extraction' | 'question_generation'

export type AiProbeCheck = 'connectivity' | 'structured_output' | 'vision'

export interface AiCapability {
  supported: boolean | null
  source: AiCapabilitySource
  checked_at: number | null
  note: string | null
}

export interface AiProvider {
  id: string
  name: string
  base_url: string
  has_api_key: boolean
  api_key_hint: string | null
  key_version: number
  timeout_seconds: number
  max_retries: number
  custom_headers: Record<string, string>
  enabled: boolean
  last_test_at: number | null
  last_test_status: AiTestStatus | null
  last_test_message: string | null
  created_at: number
  updated_at: number
}

export interface AiModel {
  id: string
  provider_id: string
  model_name: string
  display_name: string | null
  context_window: number | null
  max_output_tokens: number | null
  default_temperature: number | null
  capabilities: Partial<Record<AiCapabilityKind, AiCapability>>
  enabled: boolean
  last_probe_at: number | null
  last_probe_status: AiProbeStatus | null
  created_at: number
  updated_at: number
}

export interface CreateProvider {
  name: string
  base_url: string
  api_key?: string | null
  timeout_seconds?: number
  max_retries?: number
  custom_headers?: Record<string, string>
  enabled?: boolean
}

export interface UpdateProvider {
  name: string
  base_url: string
  api_key?: string | null
  clear_api_key?: boolean
  timeout_seconds?: number
  max_retries?: number
  custom_headers?: Record<string, string>
  enabled?: boolean
}

export interface CreateModel {
  provider_id: string
  model_name: string
  display_name?: string | null
  context_window?: number | null
  max_output_tokens?: number | null
  default_temperature?: number | null
  capabilities?: Partial<Record<AiCapabilityKind, AiCapability>>
  enabled?: boolean
}

export interface UpdateModel {
  model_name: string
  display_name?: string | null
  context_window?: number | null
  max_output_tokens?: number | null
  default_temperature?: number | null
  capabilities?: Partial<Record<AiCapabilityKind, AiCapability>> | null
  enabled?: boolean
}

export interface AiBindings {
  bindings: Record<string, string | null>
  models: AiModel[]
}

export interface AiProbeRequest {
  model_id?: string | null
  checks?: AiProbeCheck[]
}

export interface AiProbeCheckReport {
  check: AiProbeCheck
  ok: boolean
  supported: boolean | null
  error: string | null
}

export interface AiProbeResult {
  checks: AiProbeCheckReport[]
  provider: AiProvider
  model: AiModel | null
}

export interface AiUsageFilter {
  provider_id?: string | null
  model_id?: string | null
  request_type?: string | null
  status?: AiUsageStatus | null
  page?: number
  page_size?: number
}

export interface AiUsage {
  id: string
  generation_job_id: string | null
  provider_id: string | null
  model_id: string | null
  provider_name: string
  model_name: string
  request_type: string
  status: AiUsageStatus
  request_at: number
  response_at: number | null
  latency_ms: number | null
  http_status: number | null
  prompt_tokens: number | null
  completion_tokens: number | null
  total_tokens: number | null
  error_code: string | null
  error_message: string | null
  upstream_request_id: string | null
  related_entity_type: string | null
  related_entity_id: string | null
  metadata: unknown | null
  created_at: number
}

export type GenerationTaskType = 'knowledge_extraction' | 'question_generation'

export type GenerationStatus =
  | 'pending'
  | 'running'
  | 'succeeded'
  | 'partial'
  | 'failed'
  | 'cancelled'

export interface CreateKnowledgeExtraction {
  bank_id: string
  document_id: string
  page_from?: number | null
  page_to?: number | null
  model_id?: string | null
  instructions?: string | null
  idempotency_key?: string | null
}

export interface CreateGeneration {
  bank_id: string
  document_id?: string | null
  knowledge_point_ids?: string[]
  category_id?: string | null
  count?: number | null
  question_types?: QuestionType[]
  difficulty?: Difficulty | null
  model_id?: string | null
  instructions?: string | null
  auto_extract_knowledge?: boolean
  idempotency_key?: string | null
}

export interface CreateGenerationResult {
  generation_id: string
  job_id: string
  created: boolean
}

export interface GenerationFilter {
  task_type?: GenerationTaskType | null
  status?: GenerationStatus | null
  bank_id?: string | null
  document_id?: string | null
  page?: number
  page_size?: number
}

export interface Generation {
  id: string
  job_id: string | null
  task_type: GenerationTaskType
  status: GenerationStatus
  provider_id: string | null
  model_id: string | null
  provider_name: string | null
  model_name: string | null
  bank_id: string | null
  document_id: string | null
  params: unknown
  result: unknown | null
  result_count: number
  error_code: string | null
  error_message: string | null
  created_at: number
  updated_at: number
  started_at: number | null
  finished_at: number | null
}

export interface GenerationItem {
  id: string
  generation_id: string
  item_index: number
  question_id: string | null
  question_snapshot: unknown
  review_status: ReviewStatus
  validation_warnings: unknown | null
  created_at: number
  reviewed_at: number | null
  rejected_reason: string | null
}

export interface GenerationCounts {
  total: number
  pending_review: number
  approved: number
  rejected: number
}

export interface GenerationDetail extends Generation {
  items: GenerationItem[]
  counts: GenerationCounts
}

export interface GenerationDetailResponse extends GenerationDetail {
  job: Job | null
}

export interface GenerationReviewRequest {
  question_ids?: string[] | null
  all?: boolean
  reason?: string | null
}

export interface GenerationReviewSkipped {
  question_id: string
  reason: string
}

export interface GenerationReviewResult {
  approved: number
  rejected: number
  skipped: GenerationReviewSkipped[]
  counts: GenerationCounts
}
