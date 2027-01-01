import { invoke } from '@tauri-apps/api/core'
import {
  AqbClientError,
  type AqbClient,
  type AppInfo,
  type CategoriesClient,
  type HealthReport,
  type KnowledgePointsClient,
  type QuestionBanksClient,
  type QuestionsClient,
  type TagsClient,
} from './api-contract'
import type {
  Category,
  ExportFile,
  ImportReport,
  KnowledgePoint,
  List,
  Page,
  Question,
  QuestionBank,
  QuestionTag,
  QuestionVersion,
} from './contracts/content'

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
