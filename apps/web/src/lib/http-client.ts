import {
  AqbClientError,
  type AiClient,
  type ApiEnvelope,
  type AqbClient,
  type AppInfo,
  type CategoriesClient,
  type DocumentsClient,
  type HealthReport,
  type JobsClient,
  type KnowledgePointsClient,
  type QuestionBanksClient,
  type QuestionsClient,
  type TagsClient,
} from './api-contract'
import type {
  AiBindings,
  AiModel,
  AiProbeResult,
  AiProvider,
  AiUsage,
  CreateGenerationResult,
  Generation,
  GenerationDetailResponse,
  GenerationReviewResult,
} from './contracts/ai'
import type {
  Category,
  ExportFile,
  ImportReport,
  KnowledgePoint,
  List,
  Page,
  Question,
  QuestionBank,
  QuestionReviewEvent,
  QuestionTag,
  QuestionVersion,
} from './contracts/content'
import type {
  Document,
  DocumentCapabilities,
  DocumentJob,
  DocumentPage,
  DocumentPageDetail,
} from './contracts/documents'
import type { Job, JobLog } from './contracts/jobs'

type HttpMethod = 'GET' | 'POST' | 'PUT' | 'DELETE'

interface RequestOptions {
  method?: HttpMethod
  query?: object
  body?: unknown
}

function isEnvelope(value: unknown): value is ApiEnvelope<unknown> {
  return (
    typeof value === 'object' &&
    value !== null &&
    'code' in value &&
    typeof value.code === 'number' &&
    'message' in value &&
    typeof value.message === 'string' &&
    'data' in value
  )
}

function buildQuery(query?: object): string {
  if (query === undefined) {
    return ''
  }
  const params = new URLSearchParams()
  for (const [key, value] of Object.entries(query)) {
    if (value === undefined || value === null) {
      continue
    }
    if (Array.isArray(value)) {
      for (const item of value) {
        params.append(key, String(item))
      }
    } else {
      params.append(key, String(value))
    }
  }
  const serialized = params.toString()
  return serialized === '' ? '' : `?${serialized}`
}

function idPath(id: string): string {
  return encodeURIComponent(id)
}

export class HttpAqbClient implements AqbClient {
  private readonly baseUrl: string

  readonly questionBanks: QuestionBanksClient = {
    list: (status) =>
      this.request<List<QuestionBank>>('/question-banks', {
        query: { status },
      }),
    get: (id) =>
      this.request<QuestionBank>(`/question-banks/${idPath(id)}`),
    create: (request) =>
      this.request<QuestionBank>('/question-banks', {
        method: 'POST',
        body: request,
      }),
    update: (id, request) =>
      this.request<QuestionBank>(`/question-banks/${idPath(id)}`, {
        method: 'PUT',
        body: request,
      }),
    delete: async (id, expectedRevision) => {
      await this.request<unknown>(`/question-banks/${idPath(id)}`, {
        method: 'DELETE',
        query: { expected_revision: expectedRevision },
      })
    },
  }

  readonly categories: CategoriesClient = {
    list: (filter) =>
      this.request<List<Category>>('/categories', { query: filter }),
    get: (id) => this.request<Category>(`/categories/${idPath(id)}`),
    create: (request) =>
      this.request<Category>('/categories', {
        method: 'POST',
        body: request,
      }),
    update: (id, request) =>
      this.request<Category>(`/categories/${idPath(id)}`, {
        method: 'PUT',
        body: request,
      }),
    delete: async (id, expectedRevision) => {
      await this.request<unknown>(`/categories/${idPath(id)}`, {
        method: 'DELETE',
        query: { expected_revision: expectedRevision },
      })
    },
  }

  readonly knowledgePoints: KnowledgePointsClient = {
    list: (filter) =>
      this.request<List<KnowledgePoint>>('/knowledge-points', {
        query: filter,
      }),
    get: (id) =>
      this.request<KnowledgePoint>(`/knowledge-points/${idPath(id)}`),
    create: (request) =>
      this.request<KnowledgePoint>('/knowledge-points', {
        method: 'POST',
        body: request,
      }),
    update: (id, request) =>
      this.request<KnowledgePoint>(`/knowledge-points/${idPath(id)}`, {
        method: 'PUT',
        body: request,
      }),
    delete: async (id, expectedRevision) => {
      await this.request<unknown>(`/knowledge-points/${idPath(id)}`, {
        method: 'DELETE',
        query: { expected_revision: expectedRevision },
      })
    },
    merge: (sourceId, request) =>
      this.request<KnowledgePoint>(
        `/knowledge-points/${idPath(sourceId)}/merge`,
        { method: 'POST', body: request },
      ),
  }

  readonly tags: TagsClient = {
    list: () => this.request<List<QuestionTag>>('/tags'),
    get: (id) => this.request<QuestionTag>(`/tags/${idPath(id)}`),
    create: (request) =>
      this.request<QuestionTag>('/tags', { method: 'POST', body: request }),
    update: (id, request) =>
      this.request<QuestionTag>(`/tags/${idPath(id)}`, {
        method: 'PUT',
        body: request,
      }),
    delete: async (id, expectedRevision) => {
      await this.request<unknown>(`/tags/${idPath(id)}`, {
        method: 'DELETE',
        query: { expected_revision: expectedRevision },
      })
    },
  }

  readonly questions: QuestionsClient = {
    list: (filter) =>
      this.request<Page<Question>>('/questions', { query: filter }),
    get: (id) => this.request<Question>(`/questions/${idPath(id)}`),
    create: (request) =>
      this.request<Question>('/questions', { method: 'POST', body: request }),
    update: (id, request) =>
      this.request<Question>(`/questions/${idPath(id)}`, {
        method: 'PUT',
        body: request,
      }),
    delete: async (id, expectedRevision) => {
      await this.request<unknown>(`/questions/${idPath(id)}`, {
        method: 'DELETE',
        query: { expected_revision: expectedRevision },
      })
    },
    restore: (id, expectedRevision) =>
      this.request<Question>(`/questions/${idPath(id)}/restore`, {
        method: 'POST',
        body: { expected_revision: expectedRevision },
      }),
    versions: (id) =>
      this.request<List<QuestionVersion>>(
        `/questions/${idPath(id)}/versions`,
      ),
    version: (id, versionNo) =>
      this.request<QuestionVersion>(
        `/questions/${idPath(id)}/versions/${versionNo}`,
      ),
    restoreVersion: (id, versionNo, expectedRevision) =>
      this.request<Question>(
        `/questions/${idPath(id)}/versions/${versionNo}/restore`,
        {
          method: 'POST',
          body: { expected_revision: expectedRevision },
        },
      ),
    import: (request) =>
      this.request<ImportReport>('/questions/import', {
        method: 'POST',
        body: request,
      }),
    export: (request) =>
      this.request<ExportFile>('/questions/export', {
        method: 'POST',
        body: request,
      }),
    review: (id, request) =>
      this.request<Question>(`/questions/${idPath(id)}/review`, {
        method: 'POST',
        body: request,
      }),
    reviews: (id) =>
      this.request<QuestionReviewEvent[]>(
        `/questions/${idPath(id)}/reviews`,
      ),
  }

  readonly documents: DocumentsClient = {
    list: (filter) =>
      this.request<Page<Document>>('/documents', { query: filter }),
    get: (id) => this.request<Document>(`/documents/${idPath(id)}`),
    create: (request) =>
      this.request<Document>('/documents', { method: 'POST', body: request }),
    delete: async (id) => {
      await this.request<unknown>(`/documents/${idPath(id)}`, {
        method: 'DELETE',
      })
    },
    parse: (id, request) =>
      this.request<DocumentJob>(`/documents/${idPath(id)}/parse`, {
        method: 'POST',
        body: request ?? {},
      }),
    ocr: (id, request) =>
      this.request<DocumentJob>(`/documents/${idPath(id)}/ocr`, {
        method: 'POST',
        body: request ?? {},
      }),
    listPages: (id, page = 1, pageSize = 20) =>
      this.request<Page<DocumentPage>>(
        `/documents/${idPath(id)}/pages`,
        { query: { page, page_size: pageSize } },
      ),
    getPage: (id, pageNo) =>
      this.request<DocumentPageDetail>(
        `/documents/${idPath(id)}/pages/${pageNo}`,
      ),
    capabilities: () =>
      this.request<DocumentCapabilities>('/documents/capabilities'),
  }

  readonly jobs: JobsClient = {
    list: (filter) =>
      this.request<Page<Job>>('/jobs', { query: filter }),
    get: (id) => this.request<Job>(`/jobs/${idPath(id)}`),
    logs: (id, page = 1, pageSize = 20) =>
      this.request<Page<JobLog>>(`/jobs/${idPath(id)}/logs`, {
        query: { page, page_size: pageSize },
      }),
    cancel: (id) =>
      this.request<Job>(`/jobs/${idPath(id)}/cancel`, { method: 'POST' }),
  }

  readonly ai: AiClient = {
    providers: {
      list: () => this.request<AiProvider[]>('/ai/providers'),
      get: (id) => this.request<AiProvider>(`/ai/providers/${idPath(id)}`),
      create: (request) =>
        this.request<AiProvider>('/ai/providers', {
          method: 'POST',
          body: request,
        }),
      update: (id, request) =>
        this.request<AiProvider>(`/ai/providers/${idPath(id)}`, {
          method: 'PUT',
          body: request,
        }),
      delete: async (id, force = false) => {
        await this.request<unknown>(`/ai/providers/${idPath(id)}`, {
          method: 'DELETE',
          query: { force },
        })
      },
      test: (id, request) =>
        this.request<AiProbeResult>(`/ai/providers/${idPath(id)}/test`, {
          method: 'POST',
          body: request ?? {},
        }),
    },
    models: {
      list: (providerId) =>
        this.request<AiModel[]>('/ai/models', {
          query: { provider_id: providerId },
        }),
      get: (id) => this.request<AiModel>(`/ai/models/${idPath(id)}`),
      create: (request) =>
        this.request<AiModel>('/ai/models', {
          method: 'POST',
          body: request,
        }),
      update: (id, request) =>
        this.request<AiModel>(`/ai/models/${idPath(id)}`, {
          method: 'PUT',
          body: request,
        }),
      delete: async (id, force = false) => {
        await this.request<unknown>(`/ai/models/${idPath(id)}`, {
          method: 'DELETE',
          query: { force },
        })
      },
    },
    bindings: {
      get: () => this.request<AiBindings>('/ai/bindings'),
      set: (bindings) =>
        this.request<AiBindings>('/ai/bindings', {
          method: 'PUT',
          body: { bindings },
        }),
    },
    usage: {
      list: (filter) =>
        this.request<Page<AiUsage>>('/ai/usage', { query: filter }),
    },
    knowledgeExtractions: {
      create: (request) =>
        this.request<CreateGenerationResult>('/ai/knowledge-extractions', {
          method: 'POST',
          body: request,
        }),
    },
    generations: {
      list: (filter) =>
        this.request<Page<Generation>>('/ai/generations', { query: filter }),
      create: (request) =>
        this.request<CreateGenerationResult>('/ai/generations', {
          method: 'POST',
          body: request,
        }),
      get: (id) =>
        this.request<GenerationDetailResponse>(
          `/ai/generations/${idPath(id)}`,
        ),
      confirm: (id, request) =>
        this.request<GenerationReviewResult>(
          `/ai/generations/${idPath(id)}/confirm`,
          { method: 'POST', body: request ?? {} },
        ),
      reject: (id, request) =>
        this.request<GenerationReviewResult>(
          `/ai/generations/${idPath(id)}/reject`,
          { method: 'POST', body: request ?? {} },
        ),
    },
  }

  constructor(baseUrl = '/api/v1') {
    this.baseUrl = baseUrl.replace(/\/$/, '')
  }

  async getInfo(): Promise<AppInfo> {
    return this.request<AppInfo>('/info')
  }

  async getHealth(): Promise<HealthReport> {
    return this.request<HealthReport>('/health')
  }

  private async request<T>(path: string, options: RequestOptions = {}): Promise<T> {
    const headers: Record<string, string> = { Accept: 'application/json' }
    const body =
      options.body === undefined ? undefined : JSON.stringify(options.body)
    if (body !== undefined) {
      headers['Content-Type'] = 'application/json'
    }
    let response: Response
    try {
      response = await fetch(`${this.baseUrl}${path}${buildQuery(options.query)}`, {
        method: options.method ?? 'GET',
        credentials: 'same-origin',
        headers,
        ...(body === undefined ? {} : { body }),
      })
    } catch {
      throw new AqbClientError('无法连接服务器，请确认服务已启动')
    }

    const payload: unknown = await response.json().catch(() => null)
    const envelope = isEnvelope(payload) ? payload : null
    if (!response.ok || envelope === null || envelope.code !== 0) {
      throw new AqbClientError(
        envelope?.message ?? `请求失败（HTTP ${response.status}）`,
        {
          code: envelope?.code ?? null,
          requestId:
            envelope?.request_id ?? response.headers.get('X-Request-ID'),
          status: response.status,
          data: envelope?.data ?? null,
        },
      )
    }
    return envelope.data as T
  }
}
