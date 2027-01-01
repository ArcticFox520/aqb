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
  QuestionTag,
  QuestionVersion,
  UpdateBank,
  UpdateCategory,
  UpdateKnowledgePoint,
  UpdateQuestion,
  UpdateTag,
} from './contracts/content'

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
}

export interface AqbClient {
  getInfo(): Promise<AppInfo>
  getHealth(): Promise<HealthReport>
  questionBanks: QuestionBanksClient
  categories: CategoriesClient
  knowledgePoints: KnowledgePointsClient
  tags: TagsClient
  questions: QuestionsClient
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
