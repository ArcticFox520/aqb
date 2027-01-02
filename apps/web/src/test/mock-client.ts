import { vi } from 'vitest'
import type { AqbClient, AppInfo, HealthReport } from '@/lib/api-contract'
import type {
  AiBindings,
  AiModel,
  AiProbeResult,
  AiProvider,
  AiUsage,
  CreateGenerationResult,
  Generation,
  GenerationCounts,
  GenerationDetail,
  GenerationReviewResult,
} from '@/lib/contracts/ai'
import type {
  Category,
  ExportFile,
  ImportReport,
  KnowledgePoint,
  Question,
  QuestionBank,
  QuestionSource,
  QuestionTag,
  QuestionVersion,
  QuestionVersionSnapshot,
} from '@/lib/contracts/content'
import type {
  Document,
  DocumentCapabilities,
  DocumentPage,
  DocumentPageDetail,
} from '@/lib/contracts/documents'
import type { Job, JobLog } from '@/lib/contracts/jobs'
import type { ExportFileView } from '@/lib/contracts/transfers'
import type { BackupView } from '@/lib/contracts/backups'
import type {
  SettingEntry,
  SettingsView,
} from '@/lib/contracts/settings'

function baseSettingEntries(): SettingEntry[] {
  return [
    {
      key: 'review.include_exams',
      value: false,
      category: 'review',
      description: '考试成绩是否更新复习调度',
      version: 0,
      updated_at: 0,
    },
    {
      key: 'exam.auto_submit_on_timeout',
      value: true,
      category: 'exam',
      description: '考试超时是否自动交卷',
      version: 0,
      updated_at: 0,
    },
    {
      key: 'stats.timezone',
      value: 'Asia/Shanghai',
      category: 'stats',
      description: '统计日期使用的 IANA 时区',
      version: 0,
      updated_at: 0,
    },
    {
      key: 'stats.subjective_correct_ratio',
      value: 0.6,
      category: 'stats',
      description: '主观题判定为正确的得分率阈值',
      version: 0,
      updated_at: 0,
    },
    {
      key: 'backup.auto_interval_hours',
      value: 0,
      category: 'backup',
      description: '自动备份间隔小时数（0 关闭）',
      version: 0,
      updated_at: 0,
    },
    {
      key: 'backup.retention_count',
      value: 20,
      category: 'backup',
      description: '手动/自动备份保留数量',
      version: 0,
      updated_at: 0,
    },
    {
      key: 'generation.default_count',
      value: 10,
      category: 'generation',
      description: '生成题目的默认数量',
      version: 0,
      updated_at: 0,
    },
    {
      key: 'generation.default_types',
      value: [
        'single_choice',
        'multiple_choice',
        'true_false',
        'short_answer',
      ],
      category: 'generation',
      description: '默认题型列表',
      version: 0,
      updated_at: 0,
    },
    {
      key: 'generation.default_difficulty',
      value: 'medium',
      category: 'generation',
      description: '默认难度',
      version: 0,
      updated_at: 0,
    },
    {
      key: 'document.ocr_languages',
      value: 'chi_sim+eng',
      category: 'document',
      description: '默认 OCR 语言（如 chi_sim+eng）',
      version: 0,
      updated_at: 0,
    },
  ]
}

export function mockSettingsView(): SettingsView {
  return {
    entries: baseSettingEntries(),
    read_only: {
      sm2_policy: {
        initial_interval_days: 1,
        ease_default: 2.5,
        min_ease: 1.3,
        mastered_interval_days: 21,
      },
      stats_state: {
        timezone: 'Asia/Shanghai',
        subjective_correct_ratio: 0.6,
        caliber_version: 1,
        rebuilt_at: 0,
      },
      schema_version: 7,
      entry_mode: 'server',
      security_mode: 'loopback',
    },
  }
}

const emptySource: QuestionSource = {
  document_id: null,
  page_numbers: [],
  snapshot: null,
  excerpt: null,
}

const baseBank: QuestionBank = {
  id: 'bank-1',
  name: 'Mock Bank',
  description: null,
  sort_order: 0,
  status: 'active',
  revision: 1,
  created_at: 0,
  updated_at: 0,
  deleted_at: null,
}

const baseCategory: Category = {
  id: 'category-1',
  bank_id: baseBank.id,
  parent_id: null,
  name: 'Mock Category',
  description: null,
  sort_order: 0,
  revision: 1,
  created_at: 0,
  updated_at: 0,
  deleted_at: null,
}

const baseKnowledgePoint: KnowledgePoint = {
  id: 'kp-1',
  bank_id: baseBank.id,
  parent_id: null,
  name: 'Mock Knowledge Point',
  description: null,
  origin: 'manual',
  source_ai_job_id: null,
  source_document_id: null,
  source_page_numbers: [],
  source_snapshot: null,
  source_excerpt: null,
  status: 'active',
  merged_into_id: null,
  sort_order: 0,
  revision: 1,
  created_at: 0,
  updated_at: 0,
  deleted_at: null,
}

const baseTag: QuestionTag = {
  id: 'tag-1',
  name: 'Mock Tag',
  revision: 1,
  created_at: 0,
  updated_at: 0,
  deleted_at: null,
}

const baseQuestion: Question = {
  id: 'question-1',
  bank_id: baseBank.id,
  category_id: null,
  type: 'true_false',
  stem: 'Mock Question',
  options: [],
  answer_json: true,
  reference_answer: null,
  explanation: null,
  difficulty: 'medium',
  default_score: 1,
  scoring_rubric: [],
  review_status: 'approved',
  status: 'active',
  created_via: 'manual',
  ai_generated: false,
  ai_generation_job_id: null,
  source: emptySource,
  knowledge_points: [],
  tags: [],
  current_version_no: 1,
  revision: 1,
  reviewed_at: null,
  rejected_reason: null,
  created_at: 0,
  updated_at: 0,
  deleted_at: null,
}

const baseSnapshot: QuestionVersionSnapshot = {
  snapshot_version: 1,
  bank_id: baseBank.id,
  category_id: null,
  type: 'true_false',
  stem: baseQuestion.stem,
  options: [],
  answer_json: true,
  reference_answer: null,
  explanation: null,
  difficulty: 'medium',
  default_score: 1,
  scoring_rubric: [],
  knowledge_points: [],
  tags: [],
  source: emptySource,
}

const baseVersion: QuestionVersion = {
  id: 'version-1',
  question_id: baseQuestion.id,
  version_no: 1,
  snapshot: baseSnapshot,
  snapshot_version: 1,
  change_type: 'create',
  change_note: null,
  created_at: 0,
}

const baseImportReport: ImportReport = {
  imported: 0,
  failed: 0,
  errors: [],
}

const baseExportFile: ExportFile = {
  filename: 'questions-export-mock.json',
  mime_type: 'application/json',
  content_base64: '',
}

const baseExportFileView: ExportFileView = {
  id: 'export-1',
  job_id: 'job-1',
  filename: 'questions-export-mock.json',
  mime_type: 'application/json',
  size_bytes: 42,
  sha256: 'abc123',
  created_at: 0,
  deleted_at: null,
}

const baseDocumentLimitValues = {
  max_file_bytes: 100 * 1024 * 1024,
  max_image_bytes: 20 * 1024 * 1024,
  max_request_bytes: 200 * 1024 * 1024,
  max_pages: 2_000,
  max_page_text_chars: 2_000_000,
  chunk_max_chars: 12_000,
  text_threshold_chars: 20,
  max_image_side: 4_000,
  max_image_pixels: 40_000_000,
  pdf_dpi: 150,
  command_timeout_seconds: 120,
  default_ocr_languages: 'chi_sim+eng',
}

const baseDocument: Document = {
  id: 'document-1',
  bank_id: baseBank.id,
  title: 'Mock Document',
  original_filename: 'mock.pdf',
  file_ext: 'pdf',
  mime_type: 'application/pdf',
  size_bytes: 0,
  sha256: '',
  status: 'parsed',
  page_count: 1,
  parsed_page_count: 1,
  ocr_page_count: 0,
  chunk_count: 0,
  parse_config: null,
  error_message: null,
  latest_job_id: null,
  parse_started_at: null,
  parse_finished_at: null,
  created_at: 0,
  updated_at: 0,
  deleted_at: null,
}

const baseDocumentPage: DocumentPage = {
  page_no: 1,
  status: 'succeeded',
  extraction_method: 'text',
  ocr_confidence: null,
  width: null,
  height: null,
  char_count: 0,
  error_message: null,
  has_image: false,
  created_at: 0,
  updated_at: 0,
}

const baseDocumentPageDetail: DocumentPageDetail = {
  page_no: 1,
  status: 'succeeded',
  extraction_method: 'text',
  text: 'Mock page text',
  ocr_confidence: null,
  width: null,
  height: null,
  char_count: 15,
  error_message: null,
  image_base64: null,
  image_mime_type: null,
  created_at: 0,
  updated_at: 0,
}

const baseDocumentCapabilities: DocumentCapabilities = {
  poppler: {
    available: false,
    version: null,
    message: null,
  },
  tesseract: {
    available: false,
    version: null,
    message: null,
  },
  ocr_languages: ['eng'],
  limits: baseDocumentLimitValues,
}

const baseJob: Job = {
  id: 'job-1',
  kind: 'document_parse',
  status: 'succeeded',
  priority: 0,
  result: null,
  progress: 100,
  attempt: 1,
  max_attempts: 3,
  retry_of_job_id: null,
  cancel_requested: false,
  timeout_seconds: null,
  related_entity_type: null,
  related_entity_id: null,
  error_code: null,
  error_message: null,
  created_at: 0,
  updated_at: 0,
  started_at: null,
  finished_at: null,
}

const baseJobLog: JobLog = {
  id: 'job-log-1',
  job_id: baseJob.id,
  level: 'info',
  message: 'Mock job log',
  details: null,
  created_at: 0,
}

const baseAiProvider: AiProvider = {
  id: 'provider-1',
  name: 'Mock Provider',
  base_url: 'http://localhost:1234/v1',
  has_api_key: false,
  api_key_hint: null,
  key_version: 0,
  timeout_seconds: 60,
  max_retries: 2,
  custom_headers: {},
  enabled: true,
  last_test_at: null,
  last_test_status: null,
  last_test_message: null,
  created_at: 0,
  updated_at: 0,
}

const baseAiModel: AiModel = {
  id: 'model-1',
  provider_id: baseAiProvider.id,
  model_name: 'mock-model',
  display_name: 'Mock Model',
  context_window: 4096,
  max_output_tokens: 1024,
  default_temperature: 0.7,
  capabilities: {},
  enabled: true,
  last_probe_at: null,
  last_probe_status: null,
  created_at: 0,
  updated_at: 0,
}

const baseAiBindings: AiBindings = {
  bindings: {
    knowledge_extraction: null,
    question_generation: null,
  },
  models: [baseAiModel],
}

const baseAiUsage: AiUsage = {
  id: 'usage-1',
  generation_job_id: null,
  provider_id: baseAiProvider.id,
  model_id: baseAiModel.id,
  provider_name: baseAiProvider.name,
  model_name: baseAiModel.model_name,
  request_type: 'probe_connectivity',
  status: 'success',
  request_at: 0,
  response_at: 0,
  latency_ms: 0,
  http_status: 200,
  prompt_tokens: 0,
  completion_tokens: 0,
  total_tokens: 0,
  error_code: null,
  error_message: null,
  upstream_request_id: null,
  related_entity_type: 'provider',
  related_entity_id: baseAiProvider.id,
  metadata: null,
  created_at: 0,
}

const baseAiProbeResult: AiProbeResult = {
  checks: [
    {
      check: 'connectivity',
      ok: true,
      supported: true,
      error: null,
    },
  ],
  provider: baseAiProvider,
  model: baseAiModel,
}

const baseGenerationCounts: GenerationCounts = {
  total: 0,
  pending_review: 0,
  approved: 0,
  rejected: 0,
}

const baseGeneration: Generation = {
  id: 'generation-1',
  job_id: baseJob.id,
  task_type: 'question_generation',
  status: 'succeeded',
  provider_id: baseAiProvider.id,
  model_id: baseAiModel.id,
  provider_name: baseAiProvider.name,
  model_name: baseAiModel.model_name,
  bank_id: baseBank.id,
  document_id: null,
  params: {},
  result: null,
  result_count: 0,
  error_code: null,
  error_message: null,
  created_at: 0,
  updated_at: 0,
  started_at: null,
  finished_at: null,
}

const baseGenerationDetail: GenerationDetail = {
  ...baseGeneration,
  items: [],
  counts: baseGenerationCounts,
}

const baseGenerationReviewResult: GenerationReviewResult = {
  approved: 0,
  rejected: 0,
  skipped: [],
  counts: baseGenerationCounts,
}

const baseCreateGenerationResult: CreateGenerationResult = {
  generation_id: baseGeneration.id,
  job_id: baseJob.id,
  created: true,
}

export function mockQuestionBank(
  overrides: Partial<QuestionBank> = {},
): QuestionBank {
  return { ...baseBank, ...overrides }
}

export function mockCategory(
  overrides: Partial<Category> = {},
): Category {
  return { ...baseCategory, ...overrides }
}

export function mockKnowledgePoint(
  overrides: Partial<KnowledgePoint> = {},
): KnowledgePoint {
  return { ...baseKnowledgePoint, ...overrides }
}

export function mockTag(overrides: Partial<QuestionTag> = {}): QuestionTag {
  return { ...baseTag, ...overrides }
}

export function mockQuestion(overrides: Partial<Question> = {}): Question {
  return { ...baseQuestion, ...overrides }
}

export function mockQuestionVersion(
  overrides: Partial<QuestionVersion> = {},
): QuestionVersion {
  return { ...baseVersion, ...overrides }
}

export function mockImportReport(
  overrides: Partial<ImportReport> = {},
): ImportReport {
  return { ...baseImportReport, ...overrides }
}

export function mockExportFile(
  overrides: Partial<ExportFile> = {},
): ExportFile {
  return { ...baseExportFile, ...overrides }
}

export function mockExportFileView(
  overrides: Partial<ExportFileView> = {},
): ExportFileView {
  return { ...baseExportFileView, ...overrides }
}

export function mockDocument(overrides: Partial<Document> = {}): Document {
  return { ...baseDocument, ...overrides }
}

export function mockDocumentPage(
  overrides: Partial<DocumentPage> = {},
): DocumentPage {
  return { ...baseDocumentPage, ...overrides }
}

export function mockDocumentPageDetail(
  overrides: Partial<DocumentPageDetail> = {},
): DocumentPageDetail {
  return { ...baseDocumentPageDetail, ...overrides }
}

export function mockDocumentCapabilities(
  overrides: Partial<DocumentCapabilities> = {},
): DocumentCapabilities {
  return { ...baseDocumentCapabilities, ...overrides }
}

export function mockJob(overrides: Partial<Job> = {}): Job {
  return { ...baseJob, ...overrides }
}

export function mockJobLog(overrides: Partial<JobLog> = {}): JobLog {
  return { ...baseJobLog, ...overrides }
}

export function mockAiProvider(
  overrides: Partial<AiProvider> = {},
): AiProvider {
  return { ...baseAiProvider, ...overrides }
}

export function mockAiModel(overrides: Partial<AiModel> = {}): AiModel {
  return { ...baseAiModel, ...overrides }
}

export function mockAiBindings(
  overrides: Partial<AiBindings> = {},
): AiBindings {
  return { ...baseAiBindings, ...overrides }
}

export function mockAiUsage(overrides: Partial<AiUsage> = {}): AiUsage {
  return { ...baseAiUsage, ...overrides }
}

export function mockAiProbeResult(
  overrides: Partial<AiProbeResult> = {},
): AiProbeResult {
  return { ...baseAiProbeResult, ...overrides }
}

export function mockGeneration(
  overrides: Partial<Generation> = {},
): Generation {
  return { ...baseGeneration, ...overrides }
}

export function mockGenerationDetail(
  overrides: Partial<GenerationDetail> = {},
): GenerationDetail {
  return { ...baseGenerationDetail, ...overrides }
}

export function mockGenerationReviewResult(
  overrides: Partial<GenerationReviewResult> = {},
): GenerationReviewResult {
  return { ...baseGenerationReviewResult, ...overrides }
}

export function mockCreateGenerationResult(
  overrides: Partial<CreateGenerationResult> = {},
): CreateGenerationResult {
  return { ...baseCreateGenerationResult, ...overrides }
}

export function mockBackupView(
  overrides: Partial<BackupView> = {},
): BackupView {
  return {
    id: 'backup-1',
    filename: 'aqb-backup-1.zip',
    backup_type: 'manual',
    status: 'succeeded',
    format_version: 1,
    size_bytes: 1024,
    sha256: 'abc',
    includes_uploads: true,
    includes_documents: true,
    included_areas: ['uploads', 'documents', 'pages', 'answers', 'config'],
    excluded_areas: ['backups', 'logs', 'indexes', 'exports', 'imports', 'secrets'],
    note: null,
    error_message: null,
    created_at: 0,
    completed_at: 0,
    last_restored_at: null,
    restore_count: 0,
    ...overrides,
  }
}

export interface MockClientOverrides {
  getInfo?: AqbClient['getInfo']
  getHealth?: AqbClient['getHealth']
  questionBanks?: Partial<AqbClient['questionBanks']>
  categories?: Partial<AqbClient['categories']>
  knowledgePoints?: Partial<AqbClient['knowledgePoints']>
  tags?: Partial<AqbClient['tags']>
  questions?: Partial<AqbClient['questions']>
  documents?: Partial<AqbClient['documents']>
  jobs?: Partial<AqbClient['jobs']>
  ai?: {
    providers?: Partial<AqbClient['ai']['providers']>
    models?: Partial<AqbClient['ai']['models']>
    bindings?: Partial<AqbClient['ai']['bindings']>
    usage?: Partial<AqbClient['ai']['usage']>
    knowledgeExtractions?: Partial<AqbClient['ai']['knowledgeExtractions']>
    generations?: Partial<AqbClient['ai']['generations']>
  }
  practice?: Partial<AqbClient['practice']>
  grading?: Partial<AqbClient['grading']>
  mistakes?: Partial<AqbClient['mistakes']>
  favorites?: Partial<AqbClient['favorites']>
  reviews?: Partial<AqbClient['reviews']>
  exams?: Partial<AqbClient['exams']>
  statistics?: Partial<AqbClient['statistics']>
  settings?: Partial<AqbClient['settings']>
  security?: Partial<AqbClient['security']>
  backups?: Partial<AqbClient['backups']>
  exports?: Partial<AqbClient['exports']>
}

export function makeMockClient(
  overrides: MockClientOverrides = {},
): AqbClient {
  const client: AqbClient = {
    getInfo: vi.fn(
      async (): Promise<AppInfo> => ({
        name: 'AQB Next',
        version: '0.1.0',
      }),
    ),
    getHealth: vi.fn(
      async (): Promise<HealthReport> => ({
        status: 'ok',
        version: '0.1.0',
      }),
    ),
    questionBanks: {
      list: vi.fn(async () => ({ items: [], total: 0 })),
      get: vi.fn(async () => mockQuestionBank()),
      create: vi.fn(async () => mockQuestionBank()),
      update: vi.fn(async () => mockQuestionBank()),
      delete: vi.fn(async () => {}),
    },
    categories: {
      list: vi.fn(async () => ({ items: [], total: 0 })),
      get: vi.fn(async () => mockCategory()),
      create: vi.fn(async () => mockCategory()),
      update: vi.fn(async () => mockCategory()),
      delete: vi.fn(async () => {}),
    },
    knowledgePoints: {
      list: vi.fn(async () => ({ items: [], total: 0 })),
      get: vi.fn(async () => mockKnowledgePoint()),
      create: vi.fn(async () => mockKnowledgePoint()),
      update: vi.fn(async () => mockKnowledgePoint()),
      delete: vi.fn(async () => {}),
      merge: vi.fn(async () => mockKnowledgePoint()),
    },
    tags: {
      list: vi.fn(async () => ({ items: [], total: 0 })),
      get: vi.fn(async () => mockTag()),
      create: vi.fn(async () => mockTag()),
      update: vi.fn(async () => mockTag()),
      delete: vi.fn(async () => {}),
    },
    questions: {
      list: vi.fn(async () => ({
        items: [],
        total: 0,
        page: 1,
        page_size: 20,
      })),
      get: vi.fn(async () => mockQuestion()),
      create: vi.fn(async () => mockQuestion()),
      update: vi.fn(async () => mockQuestion()),
      delete: vi.fn(async () => {}),
      restore: vi.fn(async () => mockQuestion()),
      versions: vi.fn(async () => ({ items: [], total: 0 })),
      version: vi.fn(async () => mockQuestionVersion()),
      restoreVersion: vi.fn(async () => mockQuestion()),
      import: vi.fn(async () => mockImportReport()),
      export: vi.fn(async () => mockExportFile()),
      importAsync: vi.fn(async () =>
        mockJob({ kind: 'question_import', status: 'pending' }),
      ),
      exportAsync: vi.fn(async () =>
        mockJob({ kind: 'question_export', status: 'pending' }),
      ),
      review: vi.fn(async () =>
        mockQuestion({ review_status: 'approved' }),
      ),
      reviews: vi.fn(async () => []),
    },
    documents: {
      list: vi.fn(async () => ({
        items: [],
        total: 0,
        page: 1,
        page_size: 20,
      })),
      get: vi.fn(async () => mockDocument()),
      create: vi.fn(async () => mockDocument()),
      delete: vi.fn(async () => {}),
      parse: vi.fn(async () => ({ job_id: baseJob.id })),
      ocr: vi.fn(async () => ({ job_id: baseJob.id })),
      listPages: vi.fn(async () => ({
        items: [],
        total: 0,
        page: 1,
        page_size: 20,
      })),
      getPage: vi.fn(async () => mockDocumentPageDetail()),
      capabilities: vi.fn(async () => mockDocumentCapabilities()),
    },
    jobs: {
      list: vi.fn(async () => ({
        items: [],
        total: 0,
        page: 1,
        page_size: 20,
      })),
      get: vi.fn(async () => mockJob()),
      logs: vi.fn(async () => ({
        items: [],
        total: 0,
        page: 1,
        page_size: 20,
      })),
      cancel: vi.fn(async () => mockJob({ status: 'cancelled' })),
      subscribe: vi.fn(
        async (
          _id: string,
          options: Parameters<AqbClient['jobs']['subscribe']>[1],
        ) => {
          void _id
          if (options.signal?.aborted) {
            return
          }
          await new Promise<void>((resolve) => {
            options.signal?.addEventListener('abort', () => resolve(), {
              once: true,
            })
          })
        },
      ),
    },
    exports: {
      list: vi.fn(async () => ({
        items: [],
        total: 0,
        page: 1,
        page_size: 20,
      })),
      get: vi.fn(async () => mockExportFileView()),
      delete: vi.fn(async () => ({ deleted: true })),
      download: vi.fn(async () => mockExportFile()),
    },
    ai: {
      providers: {
        list: vi.fn(async () => []),
        get: vi.fn(async () => mockAiProvider()),
        create: vi.fn(async () => mockAiProvider()),
        update: vi.fn(async () => mockAiProvider()),
        delete: vi.fn(async () => {}),
        test: vi.fn(async () => mockAiProbeResult()),
      },
      models: {
        list: vi.fn(async () => []),
        get: vi.fn(async () => mockAiModel()),
        create: vi.fn(async () => mockAiModel()),
        update: vi.fn(async () => mockAiModel()),
        delete: vi.fn(async () => {}),
      },
      bindings: {
        get: vi.fn(async () => mockAiBindings()),
        set: vi.fn(async () => mockAiBindings()),
      },
      usage: {
        list: vi.fn(async () => ({
          items: [],
          total: 0,
          page: 1,
          page_size: 20,
        })),
      },
      knowledgeExtractions: {
        create: vi.fn(async () => mockCreateGenerationResult()),
      },
      generations: {
        list: vi.fn(async () => ({
          items: [],
          total: 0,
          page: 1,
          page_size: 20,
        })),
        create: vi.fn(async () => mockCreateGenerationResult()),
        get: vi.fn(async () => ({
          ...mockGenerationDetail(),
          job: mockJob(),
        })),
        confirm: vi.fn(async () => mockGenerationReviewResult()),
        reject: vi.fn(async () => mockGenerationReviewResult()),
      },
    },
    practice: {
      preview: vi.fn(async () => ({
        valid: true,
        mode: 'sequential',
        available: 0,
        requested: 0,
        selected_count: 0,
        missing_question_ids: [],
        shortage: false,
        random_seed: null,
        questions: [],
      })),
      create: vi.fn(async () => ({} as never)),
      listSessions: vi.fn(async () => ({
        items: [],
        total: 0,
        page: 1,
        page_size: 20,
      })),
      getSession: vi.fn(async () => ({} as never)),
      saveAnswer: vi.fn(async () => ({} as never)),
      submit: vi.fn(async () => ({} as never)),
      pause: vi.fn(async () => ({} as never)),
      resume: vi.fn(async () => ({} as never)),
      finish: vi.fn(async () => ({} as never)),
      uploadAttachments: vi.fn(async () => ({
        answer_id: '',
        attachments: [],
      })),
      reorderAttachments: vi.fn(async () => ({
        answer_id: '',
        attachments: [],
      })),
      processAttachment: vi.fn(async () => ({
        answer_id: '',
        attachments: [],
      })),
      deleteAttachment: vi.fn(async () => ({
        answer_id: '',
        attachments: [],
      })),
      attachmentContent: vi.fn(async () => ({
        mime_type: 'image/png',
        content_base64: '',
      })),
      triggerRecognition: vi.fn(async () => ({
        job_id: '',
        recognition_status: 'pending',
        attachment_ids: [],
      })),
      confirmRecognition: vi.fn(async () => ({
        answer_id: '',
        recognition_status: 'confirmed',
        answer_text: '',
        recognition_confirmed_at: 0,
      })),
      recognitionCapabilities: vi.fn(async () => ({
        ocr_available: false,
        ocr_message: null,
        vision_available: false,
        vision_message: null,
      })),
    },
    grading: {
      list: vi.fn(async () => ({
        items: [],
        total: 0,
        page: 1,
        page_size: 20,
      })),
      get: vi.fn(async () => ({} as never)),
      confirm: vi.fn(async () => ({} as never)),
      adjust: vi.fn(async () => ({} as never)),
      reject: vi.fn(async () => ({} as never)),
      regrade: vi.fn(async () => ({} as never)),
      batchConfirm: vi.fn(async () => ({ succeeded: [], failed: [] })),
    },
    mistakes: {
      list: vi.fn(async () => ({
        items: [],
        total: 0,
        page: 1,
        page_size: 20,
      })),
      update: vi.fn(async () => ({} as never)),
    },
    favorites: {
      list: vi.fn(async () => ({
        items: [],
        total: 0,
        page: 1,
        page_size: 20,
      })),
      create: vi.fn(async () => ({} as never)),
      update: vi.fn(async () => ({} as never)),
      delete: vi.fn(async () => {}),
    },
    reviews: {
      list: vi.fn(async () => ({
        items: [],
        total: 0,
        page: 1,
        page_size: 20,
      })),
      summary: vi.fn(async () => ({} as never)),
      get: vi.fn(async () => ({} as never)),
      events: vi.fn(async () => ({
        items: [],
        total: 0,
        page: 1,
        page_size: 20,
      })),
      allEvents: vi.fn(async () => ({
        items: [],
        total: 0,
        page: 1,
        page_size: 20,
      })),
      pause: vi.fn(async () => ({} as never)),
      resume: vi.fn(async () => ({} as never)),
      master: vi.fn(async () => ({} as never)),
      reopen: vi.fn(async () => ({} as never)),
      createSession: vi.fn(async () => ({} as never)),
    },
    exams: {
      list: vi.fn(async () => ({
        items: [],
        total: 0,
        page: 1,
        page_size: 20,
      })),
      get: vi.fn(async () => ({} as never)),
      create: vi.fn(async () => ({} as never)),
      update: vi.fn(async () => ({} as never)),
      archive: vi.fn(async () => ({} as never)),
      restore: vi.fn(async () => ({} as never)),
      publish: vi.fn(async () => ({} as never)),
      startAttempt: vi.fn(async () => ({} as never)),
      listAttempts: vi.fn(async () => ({
        items: [],
        total: 0,
        page: 1,
        page_size: 20,
      })),
      getAttempt: vi.fn(async () => ({} as never)),
      submitAttempt: vi.fn(async () => ({} as never)),
    },
    statistics: {
      overview: vi.fn(async () => ({} as never)),
      trends: vi.fn(async () => ({} as never)),
      knowledgePoints: vi.fn(async () => ({ items: [] })),
      mistakes: vi.fn(async () => ({} as never)),
      rebuild: vi.fn(async () => ({} as never)),
    },
    settings: {
      get: vi.fn(async () => ({
        settings: {
          review_include_exams: false,
          exam_auto_submit_on_timeout: true,
          stats_timezone: 'Asia/Shanghai',
          stats_subjective_correct_ratio: 0.6,
        },
        sm2_policy: {
          initial_interval_days: 1,
          ease_default: 2.5,
          min_ease: 1.3,
          mastered_interval_days: 21,
        },
        stats_state: {
          timezone: 'Asia/Shanghai',
          subjective_correct_ratio: 0.6,
          caliber_version: 1,
          rebuilt_at: 0,
        },
      })),
      update: vi.fn(async () => ({} as never)),
      list: vi.fn(async () => mockSettingsView()),
      updateOne: vi.fn(
        async (key: string, request: { value: unknown; expected_version: number }) => ({
          key,
          value: request.value,
          category: 'backup',
          description: null,
          version: request.expected_version + 1,
          updated_at: 1,
        }),
      ),
      updateBatch: vi.fn(
        async (request: {
          changes: Array<{
            key: string
            value: unknown
            expected_version: number
          }>
        }) => {
          const view = mockSettingsView()
          for (const change of request.changes) {
            const entry = view.entries.find((item) => item.key === change.key)
            if (entry) {
              entry.value = change.value
              entry.version = change.expected_version + 1
              entry.updated_at = 1
            }
          }
          return view
        },
      ),
      audit: vi.fn(async () => ({
        items: [
          {
            id: 'audit-1',
            setting_key: 'backup.retention_count',
            old_value: 20,
            new_value: 30,
            actor: 'http',
            version: 1,
            created_at: 1,
          },
        ],
        total: 1,
        page: 1,
        page_size: 10,
      })),
    },
    security: {
      lanStatus: vi.fn(async () => ({
        lan_enabled: false,
        token_configured: false,
        token_rotatable: false,
        allowed_origins: [],
        lan_cidrs: ['127.0.0.0/8', '::1/128'],
        rate_limit_per_minute: 300,
        local_only_management: true,
      })),
      lanToken: vi.fn(async () => ({ token: 'mock-lan-token' })),
      rotateLanToken: vi.fn(async () => ({ token: 'mock-rotated-token' })),
    },
    backups: {
      list: vi.fn(async () => ({
        items: [],
        total: 0,
        page: 1,
        page_size: 20,
      })),
      get: vi.fn(async () => mockBackupView()),
      create: vi.fn(async () => mockBackupView()),
      delete: vi.fn(async () => ({ deleted: true })),
      restore: vi.fn(async () => ({
        backup_id: 'backup-1',
        pre_restore_backup_id: 'pre-1',
        restart_required: true,
        warnings: [],
      })),
      restoreStatus: vi.fn(async () => ({
        phase: 'none',
        backup_id: null,
        pre_restore_backup_id: null,
        restart_required: false,
        warnings: [],
        error: null,
      })),
      download: vi.fn(async () => ({
        filename: 'aqb-backup-1.zip',
        content_base64: null,
        saved: true,
      })),
    },
  }

  return {
    ...client,
    getInfo: overrides.getInfo ?? client.getInfo,
    getHealth: overrides.getHealth ?? client.getHealth,
    questionBanks: {
      ...client.questionBanks,
      ...overrides.questionBanks,
    },
    categories: {
      ...client.categories,
      ...overrides.categories,
    },
    knowledgePoints: {
      ...client.knowledgePoints,
      ...overrides.knowledgePoints,
    },
    tags: {
      ...client.tags,
      ...overrides.tags,
    },
    questions: {
      ...client.questions,
      ...overrides.questions,
    },
    documents: {
      ...client.documents,
      ...overrides.documents,
    },
    jobs: {
      ...client.jobs,
      ...overrides.jobs,
    },
    ai: {
      providers: {
        ...client.ai.providers,
        ...overrides.ai?.providers,
      },
      models: {
        ...client.ai.models,
        ...overrides.ai?.models,
      },
      bindings: {
        ...client.ai.bindings,
        ...overrides.ai?.bindings,
      },
      usage: {
        ...client.ai.usage,
        ...overrides.ai?.usage,
      },
      knowledgeExtractions: {
        ...client.ai.knowledgeExtractions,
        ...overrides.ai?.knowledgeExtractions,
      },
      generations: {
        ...client.ai.generations,
        ...overrides.ai?.generations,
      },
    },
    practice: { ...client.practice, ...overrides.practice },
    grading: { ...client.grading, ...overrides.grading },
    mistakes: { ...client.mistakes, ...overrides.mistakes },
    favorites: { ...client.favorites, ...overrides.favorites },
    reviews: { ...client.reviews, ...overrides.reviews },
    exams: { ...client.exams, ...overrides.exams },
    statistics: { ...client.statistics, ...overrides.statistics },
    settings: { ...client.settings, ...overrides.settings },
    security: { ...client.security, ...overrides.security },
    backups: { ...client.backups, ...overrides.backups },
    exports: { ...client.exports, ...overrides.exports },
  }
}
