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
import type { Job, JobFilter, JobLog } from './contracts/jobs'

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
  review(id: string, request: ReviewQuestion): Promise<Question>
  reviews(id: string): Promise<QuestionReviewEvent[]>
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
  ai: AiClient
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
