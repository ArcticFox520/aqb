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
import type {
  BackupDownloadResult,
  BackupFilter,
  BackupView,
  CreateBackupRequest,
  RestorePrepareResult,
  RestoreStatus,
} from './contracts/backups'
import { parseJobStreamEvent, readSseStream } from './job-stream'
import { authHeaders } from './auth-token'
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
  LearningSettingsView,
  SettingsAuditEntry,
  SettingsView,
  SettingEntry,
  UpdateLearningSettingsRequest,
} from './contracts/settings'
import type { LanStatusView, LanTokenView } from './contracts/security'

type HttpMethod = 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE'

interface RequestOptions {
  method?: HttpMethod
  query?: object
  body?: unknown
  headers?: Record<string, string>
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
    importAsync: (request) =>
      this.request<Job>('/questions/import-jobs', {
        method: 'POST',
        body: request,
      }),
    exportAsync: (request) =>
      this.request<Job>('/questions/export-jobs', {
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
    subscribe: async (id, options) => {
      const headers: Record<string, string> = {
        Accept: 'text/event-stream',
        ...authHeaders(),
      }
      if (options.lastEventId !== undefined && options.lastEventId !== null) {
        headers['Last-Event-ID'] = String(options.lastEventId)
      }
      let response: Response
      try {
        response = await fetch(
          `${this.baseUrl}/jobs/${idPath(id)}/events`,
          {
            method: 'GET',
            credentials: 'same-origin',
            headers,
            signal: options.signal,
          },
        )
      } catch (error) {
        if (isAbortError(error, options.signal)) {
          return
        }
        throw new AqbClientError('无法连接任务事件流')
      }
      if (!response.ok) {
        const payload: unknown = await response.json().catch(() => null)
        const envelope = isEnvelope(payload) ? payload : null
        throw new AqbClientError(
          envelope?.message ?? `请求失败（HTTP ${response.status}）`,
          {
            code: envelope?.code ?? null,
            requestId:
              envelope?.request_id ??
              response.headers.get('X-Request-ID'),
            status: response.status,
            data: envelope?.data ?? null,
          },
        )
      }
      if (!response.body) {
        throw new AqbClientError('任务事件流不可用', {
          status: response.status,
        })
      }
      try {
        await readSseStream(
          response.body,
          (parsed) => {
            const event = parseJobStreamEvent(parsed)
            if (event !== null) {
              options.onEvent(event)
            }
          },
          options.signal,
        )
      } catch (error) {
        if (isAbortError(error, options.signal)) {
          return
        }
        throw new AqbClientError('任务事件流连接中断')
      }
    },
  }

  readonly exports: AqbClient['exports'] = {
    list: (filter?: ExportFileFilter) =>
      this.request<Page<ExportFileView>>('/exports', { query: filter }),
    get: (id: string) =>
      this.request<ExportFileView>(`/exports/${idPath(id)}`),
    delete: (id: string) =>
      this.request<{ deleted: boolean }>(`/exports/${idPath(id)}`, {
        method: 'DELETE',
      }),
    download: async (id: string): Promise<ExportFile> => {
      let response: Response
      try {
        response = await fetch(
          `${this.baseUrl}/exports/${idPath(id)}/download`,
          {
            credentials: 'same-origin',
            headers: { Accept: 'application/octet-stream', ...authHeaders() },
          },
        )
      } catch {
        throw new AqbClientError('无法连接服务器，请确认服务已启动')
      }
      if (!response.ok) {
        const payload: unknown = await response.json().catch(() => null)
        const envelope = isEnvelope(payload) ? payload : null
        throw new AqbClientError(
          envelope?.message ?? `下载失败（HTTP ${response.status}）`,
          {
            code: envelope?.code ?? null,
            requestId:
              envelope?.request_id ??
              response.headers.get('X-Request-ID'),
            status: response.status,
            data: envelope?.data ?? null,
          },
        )
      }
      const filename =
        filenameFromDisposition(response.headers.get('Content-Disposition')) ??
        `export-${id}`
      const mimeType =
        response.headers.get('Content-Type') ?? 'application/octet-stream'
      const buffer = await response.arrayBuffer()
      return {
        filename,
        mime_type: mimeType,
        content_base64: arrayBufferToBase64(buffer),
      }
    },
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

  private static idem(key?: string): Record<string, string> | undefined {
    return key === undefined || key === '' ? undefined : { 'Idempotency-Key': key }
  }

  readonly practice: AqbClient['practice'] = {
    preview: (request: PracticeSelectionRequest) =>
      this.request<PracticePreview>('/practice/preview', {
        method: 'POST',
        body: request,
      }),
    create: (request: CreatePracticeRequest, idempotencyKey?: string) =>
      this.request<CreatePracticeResult>('/practice/sessions', {
        method: 'POST',
        body: request,
        headers: HttpAqbClient.idem(idempotencyKey),
      }),
    listSessions: (filter?: PracticeSessionFilter) =>
      this.request<Page<PracticeSessionSummary>>('/practice/sessions', {
        query: filter,
      }),
    getSession: (id: string) =>
      this.request<PracticeSessionDetail>(`/practice/sessions/${idPath(id)}`),
    saveAnswer: (id: string, request: SaveAnswerRequest) =>
      this.request<PracticeSessionDetail>(
        `/practice/sessions/${idPath(id)}/answers`,
        { method: 'POST', body: request },
      ),
    submit: (
      id: string,
      request: SubmitPracticeRequest,
      idempotencyKey?: string,
    ) =>
      this.request<SubmitPracticeResult>(
        `/practice/sessions/${idPath(id)}/submit`,
        {
          method: 'POST',
          body: request,
          headers: HttpAqbClient.idem(idempotencyKey),
        },
      ),
    pause: (id: string) =>
      this.request<PracticeSessionDetail>(
        `/practice/sessions/${idPath(id)}/pause`,
        { method: 'POST' },
      ),
    resume: (id: string) =>
      this.request<PracticeSessionDetail>(
        `/practice/sessions/${idPath(id)}/resume`,
        { method: 'POST' },
      ),
    finish: (id: string, request: FinishPracticeRequest) =>
      this.request<PracticeSessionDetail>(
        `/practice/sessions/${idPath(id)}/finish`,
        { method: 'POST', body: request },
      ),
    uploadAttachments: (answerId: string, request: UploadAttachmentsRequest) =>
      this.request<AnswerAttachmentsResult>(
        `/practice/answers/${idPath(answerId)}/attachments`,
        { method: 'POST', body: request },
      ),
    reorderAttachments: (answerId: string, request: ReorderAttachmentsRequest) =>
      this.request<AnswerAttachmentsResult>(
        `/practice/answers/${idPath(answerId)}/attachments/order`,
        { method: 'PUT', body: request },
      ),
    processAttachment: (
      answerId: string,
      attachmentId: string,
      request: ProcessAttachmentRequest,
    ) =>
      this.request<AnswerAttachmentsResult>(
        `/practice/answers/${idPath(answerId)}/attachments/${idPath(attachmentId)}`,
        { method: 'PUT', body: request },
      ),
    deleteAttachment: (answerId: string, attachmentId: string) =>
      this.request<AnswerAttachmentsResult>(
        `/practice/answers/${idPath(answerId)}/attachments/${idPath(attachmentId)}`,
        { method: 'DELETE' },
      ),
    attachmentContent: (attachmentId: string, variant?: string) =>
      this.request<AttachmentContent>(
        `/practice/attachments/${idPath(attachmentId)}/content`,
        { query: { variant } },
      ),
    triggerRecognition: (
      answerId: string,
      request: TriggerRecognitionRequest,
    ) =>
      this.request<TriggerRecognitionResult>(
        `/practice/answers/${idPath(answerId)}/recognition`,
        { method: 'POST', body: request },
      ),
    confirmRecognition: (
      answerId: string,
      request: ConfirmRecognitionRequest,
    ) =>
      this.request<RecognitionConfirmResult>(
        `/practice/answers/${idPath(answerId)}/recognition/confirm`,
        { method: 'POST', body: request },
      ),
    recognitionCapabilities: () =>
      this.request<RecognitionCapabilities>('/practice/recognition/capabilities'),
  }

  readonly grading: AqbClient['grading'] = {
    list: (filter?: GradingFilter) =>
      this.request<Page<GradingListItem>>('/grading', { query: filter }),
    get: (id: string) =>
      this.request<GradingDetail>(`/grading/${idPath(id)}`),
    confirm: (id: string, idempotencyKey?: string) =>
      this.request<GradingActionResult>(`/grading/${idPath(id)}/confirm`, {
        method: 'POST',
        headers: HttpAqbClient.idem(idempotencyKey),
      }),
    adjust: (id: string, request: AdjustGradingRequest, idempotencyKey?: string) =>
      this.request<GradingActionResult>(`/grading/${idPath(id)}/adjust`, {
        method: 'POST',
        body: request,
        headers: HttpAqbClient.idem(idempotencyKey),
      }),
    reject: (id: string, request: RejectGradingRequest, idempotencyKey?: string) =>
      this.request<GradingActionResult>(`/grading/${idPath(id)}/reject`, {
        method: 'POST',
        body: request,
        headers: HttpAqbClient.idem(idempotencyKey),
      }),
    regrade: (id: string, idempotencyKey?: string) =>
      this.request<RegradeGradingResult>(`/grading/${idPath(id)}/regrade`, {
        method: 'POST',
        headers: HttpAqbClient.idem(idempotencyKey),
      }),
    batchConfirm: (request: BatchConfirmRequest) =>
      this.request<BatchConfirmResult>('/grading/batch-confirm', {
        method: 'POST',
        body: request,
      }),
  }

  readonly mistakes: AqbClient['mistakes'] = {
    list: (filter?: MistakeFilter) =>
      this.request<Page<MistakeItem>>('/mistakes', { query: filter }),
    update: (id: string, request: UpdateMistakeRequest) =>
      this.request<MistakeItem>(`/mistakes/${idPath(id)}`, {
        method: 'PATCH',
        body: request,
      }),
  }

  readonly favorites: AqbClient['favorites'] = {
    list: (filter?: FavoriteFilter) =>
      this.request<Page<FavoriteItem>>('/favorites', { query: filter }),
    create: (request: CreateFavoriteRequest) =>
      this.request<FavoriteItem>('/favorites', {
        method: 'POST',
        body: request,
      }),
    update: (id: string, request: UpdateFavoriteRequest) =>
      this.request<FavoriteItem>(`/favorites/${idPath(id)}`, {
        method: 'PATCH',
        body: request,
      }),
    delete: async (id: string) => {
      await this.request<unknown>(`/favorites/${idPath(id)}`, {
        method: 'DELETE',
      })
    },
  }

  readonly reviews: AqbClient['reviews'] = {
    list: (filter?: ReviewFilter) =>
      this.request<Page<ReviewItem>>('/reviews', { query: filter }),
    summary: () => this.request<ReviewSummary>('/reviews/summary'),
    get: (id: string) => this.request<ReviewDetail>(`/reviews/${idPath(id)}`),
    events: (id: string) =>
      this.request<Page<ReviewEventView>>(`/reviews/${idPath(id)}/events`),
    allEvents: (filter?: ReviewEventFilter) =>
      this.request<Page<ReviewEventView>>('/reviews/events', { query: filter }),
    pause: (id: string) =>
      this.request<ReviewItem>(`/reviews/${idPath(id)}/pause`, {
        method: 'POST',
      }),
    resume: (id: string) =>
      this.request<ReviewItem>(`/reviews/${idPath(id)}/resume`, {
        method: 'POST',
      }),
    master: (id: string) =>
      this.request<ReviewItem>(`/reviews/${idPath(id)}/master`, {
        method: 'POST',
      }),
    reopen: (id: string) =>
      this.request<ReviewItem>(`/reviews/${idPath(id)}/reopen`, {
        method: 'POST',
      }),
    createSession: (
      request: CreateReviewSessionRequest,
      idempotencyKey?: string,
    ) =>
      this.request<ReviewSessionResult>('/reviews/sessions', {
        method: 'POST',
        body: request,
        headers: HttpAqbClient.idem(idempotencyKey),
      }),
  }

  readonly exams: AqbClient['exams'] = {
    list: (filter?: ExamFilter) =>
      this.request<Page<ExamSummary>>('/exams', { query: filter }),
    get: (id: string) => this.request<ExamDetail>(`/exams/${idPath(id)}`),
    create: (request: CreateExamRequest, idempotencyKey?: string) =>
      this.request<CreateExamResult>('/exams', {
        method: 'POST',
        body: request,
        headers: HttpAqbClient.idem(idempotencyKey),
      }),
    update: (id: string, request: UpdateExamRequest) =>
      this.request<ExamDetail>(`/exams/${idPath(id)}`, {
        method: 'PUT',
        body: request,
      }),
    archive: (id: string) =>
      this.request<ExamSummary>(`/exams/${idPath(id)}`, { method: 'DELETE' }),
    restore: (id: string) =>
      this.request<ExamSummary>(`/exams/${idPath(id)}/restore`, {
        method: 'POST',
      }),
    publish: (id: string) =>
      this.request<ExamSummary>(`/exams/${idPath(id)}/publish`, {
        method: 'POST',
      }),
    startAttempt: (
      id: string,
      request?: StartExamRequest,
      idempotencyKey?: string,
    ) =>
      this.request<StartExamResult>(`/exams/${idPath(id)}/attempts`, {
        method: 'POST',
        body: request ?? {},
        headers: HttpAqbClient.idem(idempotencyKey),
      }),
    listAttempts: (filter?: ExamAttemptFilter) =>
      this.request<Page<ExamAttemptSummary>>('/exams/attempts', {
        query: filter,
      }),
    getAttempt: (id: string) =>
      this.request<ExamAttemptDetail>(`/exams/attempts/${idPath(id)}`),
    submitAttempt: (id: string, idempotencyKey?: string) =>
      this.request<SubmitExamResult>(`/exams/attempts/${idPath(id)}/submit`, {
        method: 'POST',
        headers: HttpAqbClient.idem(idempotencyKey),
      }),
  }

  readonly statistics: AqbClient['statistics'] = {
    overview: (query?: StatsQuery) =>
      this.request<StatsOverview>('/statistics/overview', { query }),
    trends: (query?: StatsTrendsQuery) =>
      this.request<StatsTrends>('/statistics/trends', { query }),
    knowledgePoints: (query?: StatsQuery) =>
      this.request<StatsKnowledgePoints>('/statistics/knowledge-points', {
        query,
      }),
    mistakes: (query?: StatsQuery) =>
      this.request<StatsMistakeDistribution>('/statistics/mistakes', {
        query,
      }),
    rebuild: () =>
      this.request<StatsRebuildResult>('/statistics/rebuild', {
        method: 'POST',
      }),
  }

  readonly settings: AqbClient['settings'] = {
    get: () => this.request<LearningSettingsView>('/settings/learning'),
    update: (request: UpdateLearningSettingsRequest) =>
      this.request<LearningSettingsView>('/settings/learning', {
        method: 'PUT',
        body: request,
      }),
    list: () => this.request<SettingsView>('/settings'),
    updateOne: (key, request) =>
      this.request<SettingEntry>(`/settings/${idPath(key)}`, {
        method: 'PUT',
        body: request,
      }),
    updateBatch: (request) =>
      this.request<SettingsView>('/settings', { method: 'PUT', body: request }),
    audit: (query) =>
      this.request<Page<SettingsAuditEntry>>('/settings/audit', { query }),
  }

  readonly security: AqbClient['security'] = {
    lanStatus: () => this.request<LanStatusView>('/security/lan/status'),
    lanToken: () => this.request<LanTokenView>('/security/lan/token'),
    rotateLanToken: () =>
      this.request<LanTokenView>('/security/lan/token/rotate', {
        method: 'POST',
      }),
  }

  readonly backups: AqbClient['backups'] = {
    list: (filter?: BackupFilter) =>
      this.request<Page<BackupView>>('/backups', { query: filter }),
    get: (id: string) =>
      this.request<BackupView>(`/backups/${idPath(id)}`),
    create: (request?: CreateBackupRequest) =>
      this.request<BackupView>('/backups', {
        method: 'POST',
        body: request ?? {},
      }),
    delete: (id: string) =>
      this.request<{ deleted: boolean }>(`/backups/${idPath(id)}`, {
        method: 'DELETE',
      }),
    restore: (id: string) =>
      this.request<RestorePrepareResult>(`/backups/${idPath(id)}/restore`, {
        method: 'POST',
      }),
    restoreStatus: () => this.request<RestoreStatus>('/backups/restore/status'),
    download: async (id: string): Promise<BackupDownloadResult> => {
      let response: Response
      try {
        response = await fetch(`${this.baseUrl}/backups/${idPath(id)}/download`, {
          credentials: 'same-origin',
          headers: { Accept: 'application/zip', ...authHeaders() },
        })
      } catch {
        throw new AqbClientError('无法连接服务器，请确认服务已启动')
      }
      if (!response.ok) {
        const payload: unknown = await response.json().catch(() => null)
        const envelope = isEnvelope(payload) ? payload : null
        throw new AqbClientError(
          envelope?.message ?? `下载失败（HTTP ${response.status}）`,
          {
            code: envelope?.code ?? null,
            requestId: envelope?.request_id ?? null,
            status: response.status,
            data: envelope?.data ?? null,
          },
        )
      }
      const filename =
        filenameFromDisposition(response.headers.get('Content-Disposition')) ??
        `backup-${id}.zip`
      const buffer = await response.arrayBuffer()
      return {
        filename,
        content_base64: arrayBufferToBase64(buffer),
        saved: false,
      }
    },
  }

  async getInfo(): Promise<AppInfo> {
    return this.request<AppInfo>('/info')
  }

  async getHealth(): Promise<HealthReport> {
    return this.request<HealthReport>('/health')
  }

  private async request<T>(path: string, options: RequestOptions = {}): Promise<T> {
    const headers: Record<string, string> = {
      Accept: 'application/json',
      ...authHeaders(),
      ...(options.headers ?? {}),
    }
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

function isAbortError(error: unknown, signal?: AbortSignal): boolean {
  return (
    signal?.aborted === true ||
    (error instanceof Error && error.name === 'AbortError')
  )
}

function filenameFromDisposition(value: string | null): string | null {
  if (!value) return null
  const match = /filename="?([^";]+)"?/i.exec(value)
  return match?.[1] ?? null
}

function arrayBufferToBase64(buffer: ArrayBuffer): string {
  const bytes = new Uint8Array(buffer)
  let binary = ''
  for (let index = 0; index < bytes.length; index += 1) {
    binary += String.fromCharCode(bytes[index])
  }
  return btoa(binary)
}
