import { invoke } from '@tauri-apps/api/core'
import {
  AqbClientError,
  type AiClient,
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
import { delayWithAbort } from './job-stream'
import type { ExportFileFilter, ExportFileView } from './contracts/transfers'
import type {
  BackupDownloadResult,
  BackupFilter,
  BackupView,
  CreateBackupRequest,
  RestorePrepareResult,
  RestoreStatus,
} from './contracts/backups'
import type {
  AdjustGradingRequest,
  BatchConfirmRequest,
  ConfirmRecognitionRequest,
  CreateFavoriteRequest,
  CreatePracticeRequest,
  CreateReviewSessionRequest,
  FinishPracticeRequest,
  GradingFilter,
  MistakeFilter,
  PracticeSelectionRequest,
  ProcessAttachmentRequest,
  RejectGradingRequest,
  ReorderAttachmentsRequest,
  ReviewEventFilter,
  ReviewFilter,
  SaveAnswerRequest,
  SubmitPracticeRequest,
  TriggerRecognitionRequest,
  UpdateFavoriteRequest,
  UpdateMistakeRequest,
  UploadAttachmentsRequest,
  FavoriteFilter,
  PracticeSessionFilter,
} from './contracts/learning'
import type {
  CreateExamRequest,
  ExamAttemptFilter,
  ExamFilter,
  StartExamRequest,
  UpdateExamRequest,
} from './contracts/exams'
import type {
  StatsQuery,
  StatsTrendsQuery,
} from './contracts/statistics'
import type {
  SettingsAuditEntry,
  SettingsView,
  SettingEntry,
  UpdateLearningSettingsRequest,
} from './contracts/settings'

const TAURI_JOB_POLL_INTERVAL_MS = 1_000

function toClientError(error: unknown): AqbClientError {
  if (error instanceof AqbClientError) {
    return error
  }
  if (typeof error === 'string') {
    return new AqbClientError(error.trim() === '' ? '桌面命令失败' : error)
  }
  if (typeof error === 'object' && error !== null) {
    const record = error as Record<string, unknown>
    const code = typeof record.code === 'number' ? record.code : null
    const message =
      typeof record.message === 'string' && record.message.trim() !== ''
        ? record.message
        : '桌面命令失败'
    return new AqbClientError(message, { code, data: error })
  }
  return new AqbClientError('桌面命令失败')
}

export class TauriAqbClient implements AqbClient {
  readonly questionBanks: QuestionBanksClient = {
    list: (status) =>
      this.invokeCommand<List<QuestionBank>>('list_question_banks', {
        status: status ?? null,
      }),
    get: (id) =>
      this.invokeCommand<QuestionBank>('get_question_bank', { id }),
    create: (request) =>
      this.invokeCommand<QuestionBank>('create_question_bank', { request }),
    update: (id, request) =>
      this.invokeCommand<QuestionBank>('update_question_bank', {
        id,
        request,
      }),
    delete: async (id, expectedRevision) => {
      await this.invokeCommand<unknown>('delete_question_bank', {
        id,
        expected_revision: expectedRevision,
      })
    },
  }

  readonly categories: CategoriesClient = {
    list: (filter) =>
      this.invokeCommand<List<Category>>('list_categories', {
        filter: filter ?? {},
      }),
    get: (id) => this.invokeCommand<Category>('get_category', { id }),
    create: (request) =>
      this.invokeCommand<Category>('create_category', { request }),
    update: (id, request) =>
      this.invokeCommand<Category>('update_category', { id, request }),
    delete: async (id, expectedRevision) => {
      await this.invokeCommand<unknown>('delete_category', {
        id,
        expected_revision: expectedRevision,
      })
    },
  }

  readonly knowledgePoints: KnowledgePointsClient = {
    list: (filter) =>
      this.invokeCommand<List<KnowledgePoint>>('list_knowledge_points', {
        filter: filter ?? {},
      }),
    get: (id) =>
      this.invokeCommand<KnowledgePoint>('get_knowledge_point', { id }),
    create: (request) =>
      this.invokeCommand<KnowledgePoint>('create_knowledge_point', {
        request,
      }),
    update: (id, request) =>
      this.invokeCommand<KnowledgePoint>('update_knowledge_point', {
        id,
        request,
      }),
    delete: async (id, expectedRevision) => {
      await this.invokeCommand<unknown>('delete_knowledge_point', {
        id,
        expected_revision: expectedRevision,
      })
    },
    merge: (sourceId, request) =>
      this.invokeCommand<KnowledgePoint>('merge_knowledge_points', {
        source_id: sourceId,
        request,
      }),
  }

  readonly tags: TagsClient = {
    list: () => this.invokeCommand<List<QuestionTag>>('list_tags'),
    get: (id) => this.invokeCommand<QuestionTag>('get_tag', { id }),
    create: (request) =>
      this.invokeCommand<QuestionTag>('create_tag', { request }),
    update: (id, request) =>
      this.invokeCommand<QuestionTag>('update_tag', { id, request }),
    delete: async (id, expectedRevision) => {
      await this.invokeCommand<unknown>('delete_tag', {
        id,
        expected_revision: expectedRevision,
      })
    },
  }

  readonly questions: QuestionsClient = {
    list: (filter) =>
      this.invokeCommand<Page<Question>>('list_questions', {
        filter: filter ?? {},
      }),
    get: (id) => this.invokeCommand<Question>('get_question', { id }),
    create: (request) =>
      this.invokeCommand<Question>('create_question', { request }),
    update: (id, request) =>
      this.invokeCommand<Question>('update_question', { id, request }),
    delete: async (id, expectedRevision) => {
      await this.invokeCommand<unknown>('delete_question', {
        id,
        expected_revision: expectedRevision,
      })
    },
    restore: (id, expectedRevision) =>
      this.invokeCommand<Question>('restore_question', {
        id,
        expected_revision: expectedRevision,
      }),
    versions: (id) =>
      this.invokeCommand<List<QuestionVersion>>('list_question_versions', {
        id,
      }),
    version: (id, versionNo) =>
      this.invokeCommand<QuestionVersion>('get_question_version', {
        id,
        version_no: versionNo,
      }),
    restoreVersion: (id, versionNo, expectedRevision) =>
      this.invokeCommand<Question>('restore_question_version', {
        id,
        version_no: versionNo,
        expected_revision: expectedRevision,
      }),
    import: (request) =>
      this.invokeCommand<ImportReport>('import_questions', { request }),
    export: (request) =>
      this.invokeCommand<ExportFile>('export_questions', { request }),
    importAsync: (request) =>
      this.invokeCommand<Job>('create_import_job', { request }),
    exportAsync: (request) =>
      this.invokeCommand<Job>('create_export_job', { request }),
    review: (id, request) =>
      this.invokeCommand<Question>('review_question', { id, request }),
    reviews: (id) =>
      this.invokeCommand<QuestionReviewEvent[]>('list_question_reviews', {
        id,
      }),
  }

  readonly documents: DocumentsClient = {
    list: (filter) =>
      this.invokeCommand<Page<Document>>('list_documents', {
        filter: filter ?? {},
      }),
    get: (id) => this.invokeCommand<Document>('get_document', { id }),
    create: (request) =>
      this.invokeCommand<Document>('create_document', { request }),
    delete: async (id) => {
      await this.invokeCommand<unknown>('delete_document', { id })
    },
    parse: (id, request) =>
      this.invokeCommand<DocumentJob>('parse_document', {
        id,
        request: request ?? {},
      }),
    ocr: (id, request) =>
      this.invokeCommand<DocumentJob>('ocr_document', {
        id,
        request: request ?? {},
      }),
    listPages: (id, page = 1, pageSize = 20) =>
      this.invokeCommand<Page<DocumentPage>>('list_document_pages', {
        id,
        page,
        page_size: pageSize,
      }),
    getPage: (id, pageNo) =>
      this.invokeCommand<DocumentPageDetail>('get_document_page', {
        id,
        page_no: pageNo,
      }),
    capabilities: () =>
      this.invokeCommand<DocumentCapabilities>('document_capabilities'),
  }

  readonly jobs: JobsClient = {
    list: (filter) =>
      this.invokeCommand<Page<Job>>('list_jobs', {
        filter: filter ?? {},
      }),
    get: (id) => this.invokeCommand<Job>('get_job', { id }),
    logs: (id, page = 1, pageSize = 20) =>
      this.invokeCommand<Page<JobLog>>('list_job_logs', {
        id,
        page,
        page_size: pageSize,
      }),
    cancel: (id) => this.invokeCommand<Job>('cancel_job', { id }),
    subscribe: async (id, options) => {
      let previousSignature: string | null = null
      while (!options.signal?.aborted) {
        const job = await this.invokeCommand<Job>('get_job', { id })
        const logs = await this.invokeCommand<Page<JobLog>>(
          'list_job_logs',
          {
            id,
            page: 1,
            page_size: 20,
          },
        )
        const signature = [
          job.updated_at,
          job.status,
          job.progress,
          job.attempt,
          job.cancel_requested ? '1' : '0',
          logs.total,
          logs.items.map((log) => log.id).join(','),
        ].join('|')
        if (signature !== previousSignature) {
          previousSignature = signature
          options.onEvent({
            type: 'snapshot',
            id: null,
            snapshot: {
              job,
              logs: logs.items,
              latest_event_id: 0,
            },
          })
        }
        if (job.status !== 'pending' && job.status !== 'running') {
          return
        }
        await delayWithAbort(TAURI_JOB_POLL_INTERVAL_MS, options.signal)
      }
    },
  }

  readonly exports: AqbClient['exports'] = {
    list: (filter?: ExportFileFilter) =>
      this.invokeCommand<Page<ExportFileView>>('list_exports', {
        filter: filter ?? null,
      }),
    get: (id: string) =>
      this.invokeCommand<ExportFileView>('get_export', { id }),
    delete: async (id: string) => ({
      deleted: await this.invokeCommand<boolean>('delete_export', { id }),
    }),
    download: (id: string) =>
      this.invokeCommand<ExportFile>('download_export', { id }),
  }

  readonly ai: AiClient = {
    providers: {
      list: () =>
        this.invokeCommand<AiProvider[]>('list_ai_providers'),
      get: (id) =>
        this.invokeCommand<AiProvider>('get_ai_provider', { id }),
      create: (request) =>
        this.invokeCommand<AiProvider>('create_ai_provider', { request }),
      update: (id, request) =>
        this.invokeCommand<AiProvider>('update_ai_provider', {
          id,
          request,
        }),
      delete: async (id, force = false) => {
        await this.invokeCommand<unknown>('delete_ai_provider', {
          id,
          force,
        })
      },
      test: (id, request) =>
        this.invokeCommand<AiProbeResult>('test_ai_provider', {
          id,
          request: request ?? {},
        }),
    },
    models: {
      list: (providerId) =>
        this.invokeCommand<AiModel[]>('list_ai_models', {
          provider_id: providerId ?? null,
        }),
      get: (id) => this.invokeCommand<AiModel>('get_ai_model', { id }),
      create: (request) =>
        this.invokeCommand<AiModel>('create_ai_model', { request }),
      update: (id, request) =>
        this.invokeCommand<AiModel>('update_ai_model', { id, request }),
      delete: async (id, force = false) => {
        await this.invokeCommand<unknown>('delete_ai_model', { id, force })
      },
    },
    bindings: {
      get: () => this.invokeCommand<AiBindings>('get_ai_bindings'),
      set: (bindings) =>
        this.invokeCommand<AiBindings>('set_ai_bindings', { bindings }),
    },
    usage: {
      list: (filter) =>
        this.invokeCommand<Page<AiUsage>>('list_ai_usage', {
          filter: filter ?? {},
        }),
    },
    knowledgeExtractions: {
      create: (request) =>
        this.invokeCommand<CreateGenerationResult>(
          'create_knowledge_extraction',
          { request },
        ),
    },
    generations: {
      list: (filter) =>
        this.invokeCommand<Page<Generation>>('list_generations', {
          filter: filter ?? {},
        }),
      create: (request) =>
        this.invokeCommand<CreateGenerationResult>('create_generation', {
          request,
        }),
      get: (id) =>
        this.invokeCommand<GenerationDetailResponse>('get_generation', {
          id,
        }),
      confirm: (id, request) =>
        this.invokeCommand<GenerationReviewResult>('confirm_generation', {
          generation_id: id,
          request: request ?? {},
        }),
      reject: (id, request) =>
        this.invokeCommand<GenerationReviewResult>('reject_generation', {
          generation_id: id,
          request: request ?? {},
        }),
    },
  }

  readonly practice: AqbClient['practice'] = {
    preview: (request: PracticeSelectionRequest) =>
      this.invokeCommand('practice_preview', { request }),
    create: (request: CreatePracticeRequest, idempotencyKey?: string) =>
      this.invokeCommand('practice_create', {
        request,
        idempotency_key: idempotencyKey ?? null,
      }),
    listSessions: (filter?: PracticeSessionFilter) =>
      this.invokeCommand('practice_list_sessions', { request: filter ?? {} }),
    getSession: (id: string) =>
      this.invokeCommand('practice_get_session', { id }),
    saveAnswer: (id: string, request: SaveAnswerRequest) =>
      this.invokeCommand('practice_save_answer', { id, request }),
    submit: (
      id: string,
      request: SubmitPracticeRequest,
      idempotencyKey?: string,
    ) =>
      this.invokeCommand('practice_submit', {
        id,
        request,
        idempotency_key: idempotencyKey ?? null,
      }),
    pause: (id: string) => this.invokeCommand('practice_pause', { id }),
    resume: (id: string) => this.invokeCommand('practice_resume', { id }),
    finish: (id: string, request: FinishPracticeRequest) =>
      this.invokeCommand('practice_finish', { id, request }),
    uploadAttachments: (answerId: string, request: UploadAttachmentsRequest) =>
      this.invokeCommand('practice_upload_attachments', {
        id: answerId,
        request,
      }),
    reorderAttachments: (answerId: string, request: ReorderAttachmentsRequest) =>
      this.invokeCommand('practice_reorder_attachments', {
        id: answerId,
        request,
      }),
    processAttachment: (
      answerId: string,
      attachmentId: string,
      request: ProcessAttachmentRequest,
    ) =>
      this.invokeCommand('practice_process_attachment', {
        id: answerId,
        request,
        attachment_id: attachmentId,
      }),
    deleteAttachment: (answerId: string, attachmentId: string) =>
      this.invokeCommand('practice_delete_attachment', {
        id: answerId,
        attachment_id: attachmentId,
      }),
    attachmentContent: (attachmentId: string, variant?: string) =>
      this.invokeCommand('learning_attachment_content', {
        attachment_id: attachmentId,
        variant: variant ?? null,
      }),
    triggerRecognition: (
      answerId: string,
      request: TriggerRecognitionRequest,
    ) =>
      this.invokeCommand('practice_trigger_recognition', {
        id: answerId,
        request,
      }),
    confirmRecognition: (
      answerId: string,
      request: ConfirmRecognitionRequest,
    ) =>
      this.invokeCommand('practice_confirm_recognition', {
        id: answerId,
        request,
      }),
    recognitionCapabilities: () =>
      this.invokeCommand('practice_recognition_capabilities'),
  }

  readonly grading: AqbClient['grading'] = {
    list: (filter?: GradingFilter) =>
      this.invokeCommand('grading_list', { request: filter ?? {} }),
    get: (id: string) => this.invokeCommand('grading_get', { id }),
    confirm: (id: string, idempotencyKey?: string) =>
      this.invokeCommand('grading_confirm', {
        id,
        idempotency_key: idempotencyKey ?? null,
      }),
    adjust: (id: string, request: AdjustGradingRequest, idempotencyKey?: string) =>
      this.invokeCommand('grading_adjust', {
        id,
        request,
        idempotency_key: idempotencyKey ?? null,
      }),
    reject: (id: string, request: RejectGradingRequest, idempotencyKey?: string) =>
      this.invokeCommand('grading_reject', {
        id,
        request,
        idempotency_key: idempotencyKey ?? null,
      }),
    regrade: (id: string, idempotencyKey?: string) =>
      this.invokeCommand('grading_regrade', {
        id,
        idempotency_key: idempotencyKey ?? null,
      }),
    batchConfirm: (request: BatchConfirmRequest) =>
      this.invokeCommand('grading_batch_confirm', { request }),
  }

  readonly mistakes: AqbClient['mistakes'] = {
    list: (filter?: MistakeFilter) =>
      this.invokeCommand('mistakes_list', { request: filter ?? {} }),
    update: (id: string, request: UpdateMistakeRequest) =>
      this.invokeCommand('mistake_update', { id, request }),
  }

  readonly favorites: AqbClient['favorites'] = {
    list: (filter?: FavoriteFilter) =>
      this.invokeCommand('favorites_list', { request: filter ?? {} }),
    create: (request: CreateFavoriteRequest) =>
      this.invokeCommand('favorite_create', { request }),
    update: (id: string, request: UpdateFavoriteRequest) =>
      this.invokeCommand('favorite_update', { id, request }),
    delete: async (id: string) => {
      await this.invokeCommand('favorite_delete', { id })
    },
  }

  readonly reviews: AqbClient['reviews'] = {
    list: (filter?: ReviewFilter) =>
      this.invokeCommand('reviews_list', { request: filter ?? {} }),
    summary: () => this.invokeCommand('review_summary'),
    get: (id: string) => this.invokeCommand('review_get', { id }),
    events: (id: string) => this.invokeCommand('review_events', { id }),
    allEvents: (filter?: ReviewEventFilter) =>
      this.invokeCommand('reviews_events_all', { request: filter ?? {} }),
    pause: (id: string) => this.invokeCommand('review_pause', { id }),
    resume: (id: string) => this.invokeCommand('review_resume', { id }),
    master: (id: string) => this.invokeCommand('review_master', { id }),
    reopen: (id: string) => this.invokeCommand('review_reopen', { id }),
    createSession: (
      request: CreateReviewSessionRequest,
      idempotencyKey?: string,
    ) =>
      this.invokeCommand('review_create_session', {
        request,
        idempotency_key: idempotencyKey ?? null,
      }),
  }

  readonly exams: AqbClient['exams'] = {
    list: (filter?: ExamFilter) =>
      this.invokeCommand('exams_list', { request: filter ?? {} }),
    get: (id: string) => this.invokeCommand('exam_get', { id }),
    create: (request: CreateExamRequest, idempotencyKey?: string) =>
      this.invokeCommand('exam_create', {
        request,
        idempotency_key: idempotencyKey ?? null,
      }),
    update: (id: string, request: UpdateExamRequest) =>
      this.invokeCommand('exam_update', { id, request }),
    archive: (id: string) => this.invokeCommand('exam_archive', { id }),
    restore: (id: string) => this.invokeCommand('exam_restore', { id }),
    publish: (id: string) => this.invokeCommand('exam_publish', { id }),
    startAttempt: (
      id: string,
      request?: StartExamRequest,
      idempotencyKey?: string,
    ) =>
      this.invokeCommand('exam_start_attempt', {
        id,
        request: request ?? null,
        idempotency_key: idempotencyKey ?? null,
      }),
    listAttempts: (filter?: ExamAttemptFilter) =>
      this.invokeCommand('exam_list_attempts', { request: filter ?? {} }),
    getAttempt: (id: string) => this.invokeCommand('exam_get_attempt', { id }),
    submitAttempt: (id: string, idempotencyKey?: string) =>
      this.invokeCommand('exam_submit_attempt', {
        id,
        idempotency_key: idempotencyKey ?? null,
      }),
  }

  readonly statistics: AqbClient['statistics'] = {
    overview: (query?: StatsQuery) =>
      this.invokeCommand('statistics_overview', { request: query ?? {} }),
    trends: (query?: StatsTrendsQuery) =>
      this.invokeCommand('statistics_trends', { request: query ?? {} }),
    knowledgePoints: (query?: StatsQuery) =>
      this.invokeCommand('statistics_knowledge_points', {
        request: query ?? {},
      }),
    mistakes: (query?: StatsQuery) =>
      this.invokeCommand('statistics_mistakes', { request: query ?? {} }),
    rebuild: () => this.invokeCommand('statistics_rebuild'),
  }

  readonly settings: AqbClient['settings'] = {
    get: () => this.invokeCommand('learning_settings_get'),
    update: (request: UpdateLearningSettingsRequest) =>
      this.invokeCommand('learning_settings_update', { request }),
    list: () => this.invokeCommand<SettingsView>('settings_get'),
    updateOne: (key: string, request) =>
      this.invokeCommand<SettingEntry>('settings_update', { key, request }),
    updateBatch: (request) =>
      this.invokeCommand<SettingsView>('settings_update_batch', { request }),
    audit: (query) =>
      this.invokeCommand<Page<SettingsAuditEntry>>('settings_audit', {
        key: query?.key ?? null,
        page: query?.page ?? null,
        page_size: query?.page_size ?? null,
      }),
  }

  readonly security: AqbClient['security'] = {
    lanStatus: async () => ({
      lan_enabled: false,
      token_configured: false,
      token_rotatable: false,
      allowed_origins: [],
      lan_cidrs: [],
      rate_limit_per_minute: 0,
      local_only_management: false,
    }),
    lanToken: async () => {
      throw new AqbClientError('桌面端不提供 LAN Token')
    },
    rotateLanToken: async () => {
      throw new AqbClientError('桌面端不提供 LAN Token')
    },
  }

  readonly backups: AqbClient['backups'] = {
    list: (filter?: BackupFilter) =>
      this.invokeCommand<Page<BackupView>>('backup_list', {
        filter: filter ?? null,
      }),
    get: async (id: string) => {
      const view = await this.invokeCommand<BackupView | null>('backup_get', {
        id,
      })
      if (!view) throw new AqbClientError('备份不存在')
      return view
    },
    create: (request?: CreateBackupRequest) =>
      this.invokeCommand<BackupView>('backup_create', {
        request: request ?? {},
      }),
    delete: async (id: string) => ({
      deleted: await this.invokeCommand<boolean>('backup_delete', { id }),
    }),
    restore: (id: string) =>
      this.invokeCommand<RestorePrepareResult>('backup_restore', { id }),
    restoreStatus: () =>
      this.invokeCommand<RestoreStatus>('backup_restore_status'),
    download: async (id: string): Promise<BackupDownloadResult> => {
      const saved = await this.invokeCommand<{ filename: string }>(
        'backup_download',
        { id },
      )
      return { filename: saved.filename, content_base64: null, saved: true }
    },
  }

  getInfo(): Promise<AppInfo> {
    return this.invokeCommand<AppInfo>('app_info')
  }

  getHealth(): Promise<HealthReport> {
    return this.invokeCommand<HealthReport>('health')
  }

  private async invokeCommand<T>(
    command: string,
    args?: Record<string, unknown>,
  ): Promise<T> {
    try {
      return args === undefined
        ? await invoke<T>(command)
        : await invoke<T>(command, args)
    } catch (error) {
      throw toClientError(error)
    }
  }
}
