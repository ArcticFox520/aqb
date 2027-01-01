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
