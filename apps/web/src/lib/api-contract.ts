import type {
  BankStatus,
  Category,
  CategoryFilter,
  CreateBank,
  CreateCategory,
  CreateKnowledgePoint,
  CreateQuestion,
  CreateTag,
  ExportFile,
  ExportQuestions,
  ImportQuestions,
  ImportReport,
  KnowledgePoint,
  KnowledgePointFilter,
  List,
  MergeKnowledgePoints,
  Page,
  Question,
  QuestionBank,
  QuestionFilter,
  QuestionReviewEvent,
  QuestionTag,
  QuestionVersion,
  ReviewQuestion,
  UpdateBank,
  UpdateCategory,
  UpdateKnowledgePoint,
  UpdateQuestion,
  UpdateTag,
} from './contracts/content'
import type {
  AiBindings,
  AiModel,
  AiProbeRequest,
  AiProbeResult,
  AiProvider,
  AiUsage,
  AiUsageFilter,
  CreateGeneration,
  CreateGenerationResult,
  CreateKnowledgeExtraction,
  CreateModel,
  CreateProvider,
  Generation,
  GenerationDetailResponse,
  GenerationFilter,
  GenerationReviewRequest,
  GenerationReviewResult,
  UpdateModel,
  UpdateProvider,
} from './contracts/ai'
import type {
  CreateDocument,
  Document,
  DocumentCapabilities,
  DocumentFilter,
  DocumentJob,
  DocumentOcrRequest,
  DocumentPage,
  DocumentPageDetail,
  DocumentParseRequest,
} from './contracts/documents'
import type {
  Job,
  JobFilter,
  JobLog,
  JobSubscriptionOptions,
} from './contracts/jobs'
import type { ExportFileFilter, ExportFileView } from './contracts/transfers'
import type {
  AdjustGradingRequest,
  AnswerAttachmentsResult,
  AttachmentContent,
  BatchConfirmRequest,
  BatchConfirmResult,
  ConfirmRecognitionRequest,
  CreateFavoriteRequest,
  CreatePracticeRequest,
  CreatePracticeResult,
  CreateReviewSessionRequest,
  FavoriteFilter,
  FavoriteItem,
  FinishPracticeRequest,
  GradingActionResult,
  GradingDetail,
  GradingFilter,
  GradingListItem,
  MistakeFilter,
  MistakeItem,
  PracticePreview,
  PracticeSessionDetail,
  PracticeSessionFilter,
  PracticeSessionSummary,
  PracticeSelectionRequest,
  ProcessAttachmentRequest,
  RecognitionCapabilities,
  RecognitionConfirmResult,
  RegradeGradingResult,
  RejectGradingRequest,
  ReorderAttachmentsRequest,
  ReviewDetail,
  ReviewEventFilter,
  ReviewEventView,
  ReviewFilter,
  ReviewItem,
  ReviewSessionResult,
  ReviewSummary,
  SaveAnswerRequest,
  SubmitPracticeRequest,
  SubmitPracticeResult,
  TriggerRecognitionRequest,
  TriggerRecognitionResult,
  UpdateFavoriteRequest,
  UpdateMistakeRequest,
  UploadAttachmentsRequest,
} from './contracts/learning'
import type {
  CreateExamRequest,
  CreateExamResult,
  ExamAttemptDetail,
  ExamAttemptFilter,
  ExamAttemptSummary,
  ExamDetail,
  ExamFilter,
  ExamSummary,
  StartExamRequest,
  StartExamResult,
  SubmitExamResult,
  UpdateExamRequest,
} from './contracts/exams'
import type {
  StatsKnowledgePoints,
  StatsMistakeDistribution,
  StatsOverview,
  StatsQuery,
  StatsRebuildResult,
  StatsTrends,
  StatsTrendsQuery,
} from './contracts/statistics'
import type {
  BatchUpdateSettingsRequest,
  LearningSettingsView,
  SettingEntry,
  SettingsAuditEntry,
  SettingsAuditQuery,
  SettingsView,
  UpdateLearningSettingsRequest,
  UpdateSettingRequest,
} from './contracts/settings'
import type { LanStatusView, LanTokenView } from './contracts/security'

export interface AppInfo {
  name: string
  version: string
}

export type HealthStatus = 'ok' | 'degraded'

export interface HealthReport {
  status: HealthStatus
  version: string
}

export interface ApiEnvelope<T> {
  code: number
  message: string
  data: T
  request_id?: string
}

export interface QuestionBanksClient {
  list(status?: BankStatus): Promise<List<QuestionBank>>
  get(id: string): Promise<QuestionBank>
  create(request: CreateBank): Promise<QuestionBank>
  update(id: string, request: UpdateBank): Promise<QuestionBank>
  delete(id: string, expectedRevision: number): Promise<void>
}

export interface CategoriesClient {
  list(filter?: CategoryFilter): Promise<List<Category>>
  get(id: string): Promise<Category>
  create(request: CreateCategory): Promise<Category>
  update(id: string, request: UpdateCategory): Promise<Category>
  delete(id: string, expectedRevision: number): Promise<void>
}

export interface KnowledgePointsClient {
  list(filter?: KnowledgePointFilter): Promise<List<KnowledgePoint>>
  get(id: string): Promise<KnowledgePoint>
  create(request: CreateKnowledgePoint): Promise<KnowledgePoint>
  update(
    id: string,
    request: UpdateKnowledgePoint,
  ): Promise<KnowledgePoint>
  delete(id: string, expectedRevision: number): Promise<void>
  merge(
    sourceId: string,
    request: MergeKnowledgePoints,
  ): Promise<KnowledgePoint>
}

export interface TagsClient {
  list(): Promise<List<QuestionTag>>
  get(id: string): Promise<QuestionTag>
  create(request: CreateTag): Promise<QuestionTag>
  update(id: string, request: UpdateTag): Promise<QuestionTag>
  delete(id: string, expectedRevision: number): Promise<void>
}

export interface QuestionsClient {
  list(filter?: QuestionFilter): Promise<Page<Question>>
  get(id: string): Promise<Question>
  create(request: CreateQuestion): Promise<Question>
  update(id: string, request: UpdateQuestion): Promise<Question>
  delete(id: string, expectedRevision: number): Promise<void>
  restore(id: string, expectedRevision: number): Promise<Question>
  versions(id: string): Promise<List<QuestionVersion>>
  version(id: string, versionNo: number): Promise<QuestionVersion>
  restoreVersion(
    id: string,
    versionNo: number,
    expectedRevision: number,
  ): Promise<Question>
  import(request: ImportQuestions): Promise<ImportReport>
  export(request: ExportQuestions): Promise<ExportFile>
  importAsync(request: ImportQuestions): Promise<Job>
  exportAsync(request: ExportQuestions): Promise<Job>
  review(id: string, request: ReviewQuestion): Promise<Question>
  reviews(id: string): Promise<QuestionReviewEvent[]>
}

export interface ExportsClient {
  list(filter?: ExportFileFilter): Promise<Page<ExportFileView>>
  get(id: string): Promise<ExportFileView>
  delete(id: string): Promise<{ deleted: boolean }>
  download(id: string): Promise<ExportFile>
}

export interface DocumentsClient {
  list(filter?: DocumentFilter): Promise<Page<Document>>
  get(id: string): Promise<Document>
  create(request: CreateDocument): Promise<Document>
  delete(id: string): Promise<void>
  parse(
    id: string,
    request?: DocumentParseRequest,
  ): Promise<DocumentJob>
  ocr(id: string, request?: DocumentOcrRequest): Promise<DocumentJob>
  listPages(
    id: string,
    page?: number,
    pageSize?: number,
  ): Promise<Page<DocumentPage>>
  getPage(id: string, pageNo: number): Promise<DocumentPageDetail>
  capabilities(): Promise<DocumentCapabilities>
}

export interface JobsClient {
  list(filter?: JobFilter): Promise<Page<Job>>
  get(id: string): Promise<Job>
  logs(id: string, page?: number, pageSize?: number): Promise<Page<JobLog>>
  cancel(id: string): Promise<Job>
  subscribe(id: string, options: JobSubscriptionOptions): Promise<void>
}

export interface AiProvidersClient {
  list(): Promise<AiProvider[]>
  get(id: string): Promise<AiProvider>
  create(request: CreateProvider): Promise<AiProvider>
  update(id: string, request: UpdateProvider): Promise<AiProvider>
  delete(id: string, force?: boolean): Promise<void>
  test(id: string, request?: AiProbeRequest): Promise<AiProbeResult>
}

export interface AiModelsClient {
  list(providerId?: string): Promise<AiModel[]>
  get(id: string): Promise<AiModel>
  create(request: CreateModel): Promise<AiModel>
  update(id: string, request: UpdateModel): Promise<AiModel>
  delete(id: string, force?: boolean): Promise<void>
}

export interface AiBindingsClient {
  get(): Promise<AiBindings>
  set(bindings: Record<string, string | null>): Promise<AiBindings>
}

export interface AiUsageClient {
  list(filter?: AiUsageFilter): Promise<Page<AiUsage>>
}

export interface AiKnowledgeExtractionsClient {
  create(
    request: CreateKnowledgeExtraction,
  ): Promise<CreateGenerationResult>
}

export interface AiGenerationsClient {
  list(filter?: GenerationFilter): Promise<Page<Generation>>
  create(request: CreateGeneration): Promise<CreateGenerationResult>
  get(id: string): Promise<GenerationDetailResponse>
  confirm(
    id: string,
    request?: GenerationReviewRequest,
  ): Promise<GenerationReviewResult>
  reject(
    id: string,
    request: GenerationReviewRequest,
  ): Promise<GenerationReviewResult>
}

export interface AiClient {
  providers: AiProvidersClient
  models: AiModelsClient
  bindings: AiBindingsClient
  usage: AiUsageClient
  knowledgeExtractions: AiKnowledgeExtractionsClient
  generations: AiGenerationsClient
}

export interface PracticeClient {
  preview(request: PracticeSelectionRequest): Promise<PracticePreview>
  create(
    request: CreatePracticeRequest,
    idempotencyKey?: string,
  ): Promise<CreatePracticeResult>
  listSessions(
    filter?: PracticeSessionFilter,
  ): Promise<Page<PracticeSessionSummary>>
  getSession(id: string): Promise<PracticeSessionDetail>
  saveAnswer(
    id: string,
    request: SaveAnswerRequest,
  ): Promise<PracticeSessionDetail>
  submit(
    id: string,
    request: SubmitPracticeRequest,
    idempotencyKey?: string,
  ): Promise<SubmitPracticeResult>
  pause(id: string): Promise<PracticeSessionDetail>
  resume(id: string): Promise<PracticeSessionDetail>
  finish(
    id: string,
    request: FinishPracticeRequest,
  ): Promise<PracticeSessionDetail>
  uploadAttachments(
    answerId: string,
    request: UploadAttachmentsRequest,
  ): Promise<AnswerAttachmentsResult>
  reorderAttachments(
    answerId: string,
    request: ReorderAttachmentsRequest,
  ): Promise<AnswerAttachmentsResult>
  processAttachment(
    answerId: string,
    attachmentId: string,
    request: ProcessAttachmentRequest,
  ): Promise<AnswerAttachmentsResult>
  deleteAttachment(
    answerId: string,
    attachmentId: string,
  ): Promise<AnswerAttachmentsResult>
  attachmentContent(
    attachmentId: string,
    variant?: string,
  ): Promise<AttachmentContent>
  triggerRecognition(
    answerId: string,
    request: TriggerRecognitionRequest,
  ): Promise<TriggerRecognitionResult>
  confirmRecognition(
    answerId: string,
    request: ConfirmRecognitionRequest,
  ): Promise<RecognitionConfirmResult>
  recognitionCapabilities(): Promise<RecognitionCapabilities>
}

export interface GradingClient {
  list(filter?: GradingFilter): Promise<Page<GradingListItem>>
  get(id: string): Promise<GradingDetail>
  confirm(id: string, idempotencyKey?: string): Promise<GradingActionResult>
  adjust(
    id: string,
    request: AdjustGradingRequest,
    idempotencyKey?: string,
  ): Promise<GradingActionResult>
  reject(
    id: string,
    request: RejectGradingRequest,
    idempotencyKey?: string,
  ): Promise<GradingActionResult>
  regrade(id: string, idempotencyKey?: string): Promise<RegradeGradingResult>
  batchConfirm(request: BatchConfirmRequest): Promise<BatchConfirmResult>
}

export interface MistakesClient {
  list(filter?: MistakeFilter): Promise<Page<MistakeItem>>
  update(id: string, request: UpdateMistakeRequest): Promise<MistakeItem>
}

export interface FavoritesClient {
  list(filter?: FavoriteFilter): Promise<Page<FavoriteItem>>
  create(request: CreateFavoriteRequest): Promise<FavoriteItem>
  update(id: string, request: UpdateFavoriteRequest): Promise<FavoriteItem>
  delete(id: string): Promise<void>
}

export interface ReviewsClient {
  list(filter?: ReviewFilter): Promise<Page<ReviewItem>>
  summary(): Promise<ReviewSummary>
  get(id: string): Promise<ReviewDetail>
  events(id: string): Promise<Page<ReviewEventView>>
  allEvents(filter?: ReviewEventFilter): Promise<Page<ReviewEventView>>
  pause(id: string): Promise<ReviewItem>
  resume(id: string): Promise<ReviewItem>
  master(id: string): Promise<ReviewItem>
  reopen(id: string): Promise<ReviewItem>
  createSession(
    request: CreateReviewSessionRequest,
    idempotencyKey?: string,
  ): Promise<ReviewSessionResult>
}

export interface ExamsClient {
  list(filter?: ExamFilter): Promise<Page<ExamSummary>>
  get(id: string): Promise<ExamDetail>
  create(
    request: CreateExamRequest,
    idempotencyKey?: string,
  ): Promise<CreateExamResult>
  update(id: string, request: UpdateExamRequest): Promise<ExamDetail>
  archive(id: string): Promise<ExamSummary>
  restore(id: string): Promise<ExamSummary>
  publish(id: string): Promise<ExamSummary>
  startAttempt(
    id: string,
    request?: StartExamRequest,
    idempotencyKey?: string,
  ): Promise<StartExamResult>
  listAttempts(
    filter?: ExamAttemptFilter,
  ): Promise<Page<ExamAttemptSummary>>
  getAttempt(id: string): Promise<ExamAttemptDetail>
  submitAttempt(
    id: string,
    idempotencyKey?: string,
  ): Promise<SubmitExamResult>
}

export interface StatisticsClient {
  overview(query?: StatsQuery): Promise<StatsOverview>
  trends(query?: StatsTrendsQuery): Promise<StatsTrends>
  knowledgePoints(query?: StatsQuery): Promise<StatsKnowledgePoints>
  mistakes(query?: StatsQuery): Promise<StatsMistakeDistribution>
  rebuild(): Promise<StatsRebuildResult>
}

export interface LearningSettingsClient {
  get(): Promise<LearningSettingsView>
  update(request: UpdateLearningSettingsRequest): Promise<LearningSettingsView>
}

export interface SettingsClient extends LearningSettingsClient {
  list(): Promise<SettingsView>
  updateOne(key: string, request: UpdateSettingRequest): Promise<SettingEntry>
  updateBatch(request: BatchUpdateSettingsRequest): Promise<SettingsView>
  audit(query?: SettingsAuditQuery): Promise<import('./contracts/content').Page<SettingsAuditEntry>>
}

export interface SecurityClient {
  lanStatus(): Promise<LanStatusView>
  lanToken(): Promise<LanTokenView>
  rotateLanToken(): Promise<LanTokenView>
}


import type {
  BackupDownloadResult,
  BackupFilter,
  BackupView,
  CreateBackupRequest,
  RestorePrepareResult,
  RestoreStatus,
} from './contracts/backups'

export interface BackupsClient {
  list(filter?: BackupFilter): Promise<import('./contracts/content').Page<BackupView>>
  get(id: string): Promise<BackupView>
  create(request?: CreateBackupRequest): Promise<BackupView>
  delete(id: string): Promise<{ deleted: boolean }>
  restore(id: string): Promise<RestorePrepareResult>
  restoreStatus(): Promise<RestoreStatus>
  download(id: string): Promise<BackupDownloadResult>
}

export interface AqbClient {
  getInfo(): Promise<AppInfo>
  getHealth(): Promise<HealthReport>
  questionBanks: QuestionBanksClient
  categories: CategoriesClient
  knowledgePoints: KnowledgePointsClient
  tags: TagsClient
  questions: QuestionsClient
  documents: DocumentsClient
  jobs: JobsClient
  exports: ExportsClient
  ai: AiClient
  practice: PracticeClient
  grading: GradingClient
  mistakes: MistakesClient
  favorites: FavoritesClient
  reviews: ReviewsClient
  exams: ExamsClient
  statistics: StatisticsClient
  settings: SettingsClient
  security: SecurityClient
  backups: BackupsClient
}

export class AqbClientError extends Error {
  readonly code: number | null
  readonly requestId: string | null
  readonly status: number
  readonly data: unknown

  constructor(
    message: string,
    options: {
      code?: number | null
      requestId?: string | null
      status?: number
      data?: unknown
    } = {},
  ) {
    super(message)
    this.name = 'AqbClientError'
    this.code = options.code ?? null
    this.requestId = options.requestId ?? null
    this.status = options.status ?? 0
    this.data = options.data ?? null
  }
}
