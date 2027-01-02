import { beforeEach, describe, expect, it, vi } from 'vitest'

const invokeMock = vi.hoisted(() => vi.fn())

vi.mock('@tauri-apps/api/core', () => ({
  invoke: invokeMock,
}))

import { TauriAqbClient } from './tauri-client'
import { mockJob } from '@/test/mock-client'

describe('TauriAqbClient', () => {
  beforeEach(() => {
    invokeMock.mockReset()
  })

  it('maps getHealth to the health command', async () => {
    invokeMock.mockResolvedValue({ status: 'ok', version: '0.1.0' })

    const result = await new TauriAqbClient().getHealth()

    expect(invokeMock).toHaveBeenCalledWith('health')
    expect(result).toEqual({ status: 'ok', version: '0.1.0' })
  })

  it('maps getInfo to the app_info command', async () => {
    invokeMock.mockResolvedValue({ name: 'AQB Next', version: '0.1.0' })

    await new TauriAqbClient().getInfo()

    expect(invokeMock).toHaveBeenCalledWith('app_info')
  })
})

describe('TauriAqbClient settings and security command mapping', () => {
  it('maps unified settings commands and reports desktop LAN limits', async () => {
    invokeMock.mockResolvedValue({})
    const client = new TauriAqbClient()

    await client.settings.list()
    expect(invokeMock).toHaveBeenLastCalledWith('settings_get')
    await client.settings.updateOne('backup.retention_count', {
      value: 30,
      expected_version: 1,
    })
    expect(invokeMock).toHaveBeenLastCalledWith('settings_update', {
      key: 'backup.retention_count',
      request: { value: 30, expected_version: 1 },
    })
    await client.settings.updateBatch({
      changes: [{ key: 'backup.retention_count', value: 30, expected_version: 1 }],
    })
    expect(invokeMock).toHaveBeenLastCalledWith('settings_update_batch', {
      request: {
        changes: [{ key: 'backup.retention_count', value: 30, expected_version: 1 }],
      },
    })
    await client.settings.audit({ key: 'backup.retention_count', page: 2 })
    expect(invokeMock).toHaveBeenLastCalledWith('settings_audit', {
      key: 'backup.retention_count',
      page: 2,
      page_size: null,
    })

    const status = await client.security.lanStatus()
    expect(status.lan_enabled).toBe(false)
    await expect(client.security.lanToken()).rejects.toMatchObject({
      message: '桌面端不提供 LAN Token',
    })
    await expect(client.security.rotateLanToken()).rejects.toMatchObject({
      message: '桌面端不提供 LAN Token',
    })
  })
})

describe('TauriAqbClient content command mapping', () => {
  const bankUpdate = {
    expected_revision: 2,
    name: 'Renamed',
    description: null,
    sort_order: 0,
    status: 'active' as const,
  }
  const categoryUpdate = {
    expected_revision: 1,
    name: 'Renamed',
    description: null,
    sort_order: 0,
    parent_id: null,
  }
  const knowledgePointUpdate = {
    expected_revision: 1,
    name: 'Renamed',
    description: null,
    sort_order: 0,
    parent_id: null,
  }
  const questionUpdate = {
    expected_revision: 1,
    category_id: null,
    type: 'true_false' as const,
    stem: 'Stem',
    options: [],
    answer_json: true,
    reference_answer: null,
    explanation: null,
    difficulty: 'medium' as const,
    default_score: 1,
    scoring_rubric: [],
    knowledge_point_ids: [],
    primary_knowledge_point_id: null,
    tag_ids: [],
  }
  const questionFilter = {
    bank_id: 'bank-1',
    type: 'single_choice' as const,
  }

  it('maps every resource method to the snake_case command and arguments', async () => {
    const cases: Array<{
      name: string
      run: (client: TauriAqbClient) => Promise<unknown>
      command: string
      args?: Record<string, unknown>
    }> = [
      {
        name: 'questionBanks.list(status)',
        run: (client) => client.questionBanks.list('active'),
        command: 'list_question_banks',
        args: { status: 'active' },
      },
      {
        name: 'questionBanks.list()',
        run: (client) => client.questionBanks.list(),
        command: 'list_question_banks',
        args: { status: null },
      },
      {
        name: 'questionBanks.get',
        run: (client) => client.questionBanks.get('bank-1'),
        command: 'get_question_bank',
        args: { id: 'bank-1' },
      },
      {
        name: 'questionBanks.create',
        run: (client) => client.questionBanks.create({ name: 'Bank' }),
        command: 'create_question_bank',
        args: { request: { name: 'Bank' } },
      },
      {
        name: 'questionBanks.update',
        run: (client) => client.questionBanks.update('bank-1', bankUpdate),
        command: 'update_question_bank',
        args: { id: 'bank-1', request: bankUpdate },
      },
      {
        name: 'questionBanks.delete',
        run: (client) => client.questionBanks.delete('bank-1', 2),
        command: 'delete_question_bank',
        args: { id: 'bank-1', expected_revision: 2 },
      },
      {
        name: 'categories.list',
        run: (client) => client.categories.list({ bank_id: 'bank-1' }),
        command: 'list_categories',
        args: { filter: { bank_id: 'bank-1' } },
      },
      {
        name: 'categories.get',
        run: (client) => client.categories.get('category-1'),
        command: 'get_category',
        args: { id: 'category-1' },
      },
      {
        name: 'categories.create',
        run: (client) =>
          client.categories.create({
            bank_id: 'bank-1',
            name: 'Category',
          }),
        command: 'create_category',
        args: {
          request: { bank_id: 'bank-1', name: 'Category' },
        },
      },
      {
        name: 'categories.update',
        run: (client) => client.categories.update('category-1', categoryUpdate),
        command: 'update_category',
        args: { id: 'category-1', request: categoryUpdate },
      },
      {
        name: 'categories.delete',
        run: (client) => client.categories.delete('category-1', 1),
        command: 'delete_category',
        args: { id: 'category-1', expected_revision: 1 },
      },
      {
        name: 'knowledgePoints.list',
        run: (client) =>
          client.knowledgePoints.list({
            bank_id: 'bank-1',
            include_deleted: true,
          }),
        command: 'list_knowledge_points',
        args: {
          filter: { bank_id: 'bank-1', include_deleted: true },
        },
      },
      {
        name: 'knowledgePoints.get',
        run: (client) => client.knowledgePoints.get('kp-1'),
        command: 'get_knowledge_point',
        args: { id: 'kp-1' },
      },
      {
        name: 'knowledgePoints.create',
        run: (client) =>
          client.knowledgePoints.create({
            bank_id: 'bank-1',
            name: 'Point',
          }),
        command: 'create_knowledge_point',
        args: {
          request: { bank_id: 'bank-1', name: 'Point' },
        },
      },
      {
        name: 'knowledgePoints.update',
        run: (client) =>
          client.knowledgePoints.update('kp-1', knowledgePointUpdate),
        command: 'update_knowledge_point',
        args: { id: 'kp-1', request: knowledgePointUpdate },
      },
      {
        name: 'knowledgePoints.delete',
        run: (client) => client.knowledgePoints.delete('kp-1', 1),
        command: 'delete_knowledge_point',
        args: { id: 'kp-1', expected_revision: 1 },
      },
      {
        name: 'knowledgePoints.merge',
        run: (client) =>
          client.knowledgePoints.merge('kp-1', {
            target_id: 'kp-2',
            source_expected_revision: 1,
            target_expected_revision: 2,
          }),
        command: 'merge_knowledge_points',
        args: {
          source_id: 'kp-1',
          request: {
            target_id: 'kp-2',
            source_expected_revision: 1,
            target_expected_revision: 2,
          },
        },
      },
      {
        name: 'tags.list',
        run: (client) => client.tags.list(),
        command: 'list_tags',
      },
      {
        name: 'tags.get',
        run: (client) => client.tags.get('tag-1'),
        command: 'get_tag',
        args: { id: 'tag-1' },
      },
      {
        name: 'tags.create',
        run: (client) => client.tags.create({ name: 'Tag' }),
        command: 'create_tag',
        args: { request: { name: 'Tag' } },
      },
      {
        name: 'tags.update',
        run: (client) =>
          client.tags.update('tag-1', { expected_revision: 2, name: 'New' }),
        command: 'update_tag',
        args: {
          id: 'tag-1',
          request: { expected_revision: 2, name: 'New' },
        },
      },
      {
        name: 'tags.delete',
        run: (client) => client.tags.delete('tag-1', 2),
        command: 'delete_tag',
        args: { id: 'tag-1', expected_revision: 2 },
      },
      {
        name: 'questions.list',
        run: (client) => client.questions.list(questionFilter),
        command: 'list_questions',
        args: { filter: questionFilter },
      },
      {
        name: 'questions.get',
        run: (client) => client.questions.get('question-1'),
        command: 'get_question',
        args: { id: 'question-1' },
      },
      {
        name: 'questions.create',
        run: (client) =>
          client.questions.create({
            bank_id: 'bank-1',
            type: 'true_false',
            stem: 'Stem',
            answer_json: true,
          }),
        command: 'create_question',
        args: {
          request: {
            bank_id: 'bank-1',
            type: 'true_false',
            stem: 'Stem',
            answer_json: true,
          },
        },
      },
      {
        name: 'questions.update',
        run: (client) => client.questions.update('question-1', questionUpdate),
        command: 'update_question',
        args: { id: 'question-1', request: questionUpdate },
      },
      {
        name: 'questions.delete',
        run: (client) => client.questions.delete('question-1', 3),
        command: 'delete_question',
        args: { id: 'question-1', expected_revision: 3 },
      },
      {
        name: 'questions.restore',
        run: (client) => client.questions.restore('question-1', 4),
        command: 'restore_question',
        args: { id: 'question-1', expected_revision: 4 },
      },
      {
        name: 'questions.importAsync',
        run: (client) =>
          client.questions.importAsync({
            bank_id: 'bank-1',
            filename: 'questions.json',
            content_base64: 'e30=',
          }),
        command: 'create_import_job',
        args: {
          request: {
            bank_id: 'bank-1',
            filename: 'questions.json',
            content_base64: 'e30=',
          },
        },
      },
      {
        name: 'questions.exportAsync',
        run: (client) =>
          client.questions.exportAsync({
            format: 'json',
            filter: { bank_id: 'bank-1' },
          }),
        command: 'create_export_job',
        args: {
          request: {
            format: 'json',
            filter: { bank_id: 'bank-1' },
          },
        },
      },
      {
        name: 'exports.list',
        run: (client) =>
          client.exports.list({ page: 2, page_size: 5 }),
        command: 'list_exports',
        args: { filter: { page: 2, page_size: 5 } },
      },
      {
        name: 'exports.get',
        run: (client) => client.exports.get('export-1'),
        command: 'get_export',
        args: { id: 'export-1' },
      },
      {
        name: 'exports.delete',
        run: (client) => client.exports.delete('export-1'),
        command: 'delete_export',
        args: { id: 'export-1' },
      },
      {
        name: 'exports.download',
        run: (client) => client.exports.download('export-1'),
        command: 'download_export',
        args: { id: 'export-1' },
      },
      {
        name: 'questions.versions',
        run: (client) => client.questions.versions('question-1'),
        command: 'list_question_versions',
        args: { id: 'question-1' },
      },
      {
        name: 'questions.version',
        run: (client) => client.questions.version('question-1', 2),
        command: 'get_question_version',
        args: { id: 'question-1', version_no: 2 },
      },
      {
        name: 'questions.restoreVersion',
        run: (client) =>
          client.questions.restoreVersion('question-1', 2, 3),
        command: 'restore_question_version',
        args: { id: 'question-1', version_no: 2, expected_revision: 3 },
      },
      {
        name: 'questions.import',
        run: (client) =>
          client.questions.import({
            bank_id: 'bank-1',
            filename: 'questions.json',
            content_base64: 'e30=',
          }),
        command: 'import_questions',
        args: {
          request: {
            bank_id: 'bank-1',
            filename: 'questions.json',
            content_base64: 'e30=',
          },
        },
      },
      {
        name: 'questions.export',
        run: (client) =>
          client.questions.export({
            format: 'json',
            filter: { bank_id: 'bank-1' },
          }),
        command: 'export_questions',
        args: {
          request: {
            format: 'json',
            filter: { bank_id: 'bank-1' },
          },
        },
      },
    ]

    for (const testCase of cases) {
      invokeMock.mockReset()
      invokeMock.mockResolvedValue({})
      const client = new TauriAqbClient()

      await testCase.run(client)

      if (testCase.args) {
        expect(
          invokeMock,
          testCase.name,
        ).toHaveBeenCalledWith(testCase.command, testCase.args)
      } else {
        expect(invokeMock, testCase.name).toHaveBeenCalledWith(testCase.command)
      }
    }
  })

  it('normalizes rejection objects and strings into AqbClientError', async () => {
    const client = new TauriAqbClient()
    invokeMock.mockRejectedValueOnce({
      code: 40901,
      message: '记录已被更新',
    })

    await expect(
      client.questionBanks.create({ name: 'Bank' }),
    ).rejects.toMatchObject({
      name: 'AqbClientError',
      code: 40901,
      message: '记录已被更新',
      status: 0,
      requestId: null,
    })

    invokeMock.mockRejectedValueOnce('桌面命令失败')
    await expect(client.getHealth()).rejects.toMatchObject({
      name: 'AqbClientError',
      code: null,
      message: '桌面命令失败',
    })
  })
})

describe('TauriAqbClient phase 4 command mapping', () => {
  it('maps every phase 4 resource method to the snake_case command and arguments', async () => {
    const cases: Array<{
      name: string
      run: (client: TauriAqbClient) => Promise<unknown>
      command: string
      args?: Record<string, unknown>
    }> = [
      {
        name: 'documents.list',
        run: (client) => client.documents.list({ bank_id: 'bank-1' }),
        command: 'list_documents',
        args: { filter: { bank_id: 'bank-1' } },
      },
      {
        name: 'documents.get',
        run: (client) => client.documents.get('document-1'),
        command: 'get_document',
        args: { id: 'document-1' },
      },
      {
        name: 'documents.create',
        run: (client) =>
          client.documents.create({
            filename: 'doc.pdf',
            content_base64: 'JVBERi0=',
          }),
        command: 'create_document',
        args: {
          request: { filename: 'doc.pdf', content_base64: 'JVBERi0=' },
        },
      },
      {
        name: 'documents.delete',
        run: (client) => client.documents.delete('document-1'),
        command: 'delete_document',
        args: { id: 'document-1' },
      },
      {
        name: 'documents.parse',
        run: (client) =>
          client.documents.parse('document-1', { force: true }),
        command: 'parse_document',
        args: { id: 'document-1', request: { force: true } },
      },
      {
        name: 'documents.parse defaults',
        run: (client) => client.documents.parse('document-1'),
        command: 'parse_document',
        args: { id: 'document-1', request: {} },
      },
      {
        name: 'documents.ocr',
        run: (client) =>
          client.documents.ocr('document-1', { force: true }),
        command: 'ocr_document',
        args: { id: 'document-1', request: { force: true } },
      },
      {
        name: 'documents.listPages',
        run: (client) => client.documents.listPages('document-1'),
        command: 'list_document_pages',
        args: { id: 'document-1', page: 1, page_size: 20 },
      },
      {
        name: 'documents.listPages page',
        run: (client) => client.documents.listPages('document-1', 2, 10),
        command: 'list_document_pages',
        args: { id: 'document-1', page: 2, page_size: 10 },
      },
      {
        name: 'documents.getPage',
        run: (client) => client.documents.getPage('document-1', 3),
        command: 'get_document_page',
        args: { id: 'document-1', page_no: 3 },
      },
      {
        name: 'documents.capabilities',
        run: (client) => client.documents.capabilities(),
        command: 'document_capabilities',
      },
      {
        name: 'jobs.list',
        run: (client) =>
          client.jobs.list({ kind: 'document_parse', status: 'pending' }),
        command: 'list_jobs',
        args: {
          filter: { kind: 'document_parse', status: 'pending' },
        },
      },
      {
        name: 'jobs.get',
        run: (client) => client.jobs.get('job-1'),
        command: 'get_job',
        args: { id: 'job-1' },
      },
      {
        name: 'jobs.logs',
        run: (client) => client.jobs.logs('job-1'),
        command: 'list_job_logs',
        args: { id: 'job-1', page: 1, page_size: 20 },
      },
      {
        name: 'jobs.cancel',
        run: (client) => client.jobs.cancel('job-1'),
        command: 'cancel_job',
        args: { id: 'job-1' },
      },
      {
        name: 'ai.providers.list',
        run: (client) => client.ai.providers.list(),
        command: 'list_ai_providers',
      },
      {
        name: 'ai.providers.get',
        run: (client) => client.ai.providers.get('provider-1'),
        command: 'get_ai_provider',
        args: { id: 'provider-1' },
      },
      {
        name: 'ai.providers.create',
        run: (client) =>
          client.ai.providers.create({
            name: 'Provider',
            base_url: 'http://localhost:1234/v1',
          }),
        command: 'create_ai_provider',
        args: {
          request: {
            name: 'Provider',
            base_url: 'http://localhost:1234/v1',
          },
        },
      },
      {
        name: 'ai.providers.update',
        run: (client) =>
          client.ai.providers.update('provider-1', {
            name: 'Provider',
            base_url: 'http://localhost:1234/v1',
          }),
        command: 'update_ai_provider',
        args: {
          id: 'provider-1',
          request: {
            name: 'Provider',
            base_url: 'http://localhost:1234/v1',
          },
        },
      },
      {
        name: 'ai.providers.delete',
        run: (client) => client.ai.providers.delete('provider-1', true),
        command: 'delete_ai_provider',
        args: { id: 'provider-1', force: true },
      },
      {
        name: 'ai.providers.delete defaults',
        run: (client) => client.ai.providers.delete('provider-1'),
        command: 'delete_ai_provider',
        args: { id: 'provider-1', force: false },
      },
      {
        name: 'ai.providers.test',
        run: (client) =>
          client.ai.providers.test('provider-1', {
            checks: ['connectivity'],
          }),
        command: 'test_ai_provider',
        args: {
          id: 'provider-1',
          request: { checks: ['connectivity'] },
        },
      },
      {
        name: 'ai.models.list',
        run: (client) => client.ai.models.list('provider-1'),
        command: 'list_ai_models',
        args: { provider_id: 'provider-1' },
      },
      {
        name: 'ai.models.list defaults',
        run: (client) => client.ai.models.list(),
        command: 'list_ai_models',
        args: { provider_id: null },
      },
      {
        name: 'ai.models.get',
        run: (client) => client.ai.models.get('model-1'),
        command: 'get_ai_model',
        args: { id: 'model-1' },
      },
      {
        name: 'ai.models.create',
        run: (client) =>
          client.ai.models.create({
            provider_id: 'provider-1',
            model_name: 'model',
          }),
        command: 'create_ai_model',
        args: {
          request: { provider_id: 'provider-1', model_name: 'model' },
        },
      },
      {
        name: 'ai.models.update',
        run: (client) =>
          client.ai.models.update('model-1', {
            model_name: 'model',
          }),
        command: 'update_ai_model',
        args: { id: 'model-1', request: { model_name: 'model' } },
      },
      {
        name: 'ai.models.delete',
        run: (client) => client.ai.models.delete('model-1'),
        command: 'delete_ai_model',
        args: { id: 'model-1', force: false },
      },
      {
        name: 'ai.bindings.get',
        run: (client) => client.ai.bindings.get(),
        command: 'get_ai_bindings',
      },
      {
        name: 'ai.bindings.set',
        run: (client) =>
          client.ai.bindings.set({ question_generation: 'model-1' }),
        command: 'set_ai_bindings',
        args: { bindings: { question_generation: 'model-1' } },
      },
      {
        name: 'ai.usage.list',
        run: (client) =>
          client.ai.usage.list({ provider_id: 'provider-1' }),
        command: 'list_ai_usage',
        args: { filter: { provider_id: 'provider-1' } },
      },
      {
        name: 'ai.knowledgeExtractions.create',
        run: (client) =>
          client.ai.knowledgeExtractions.create({
            bank_id: 'bank-1',
            document_id: 'document-1',
          }),
        command: 'create_knowledge_extraction',
        args: {
          request: {
            bank_id: 'bank-1',
            document_id: 'document-1',
          },
        },
      },
      {
        name: 'ai.generations.list',
        run: (client) =>
          client.ai.generations.list({
            task_type: 'question_generation',
          }),
        command: 'list_generations',
        args: { filter: { task_type: 'question_generation' } },
      },
      {
        name: 'ai.generations.create',
        run: (client) =>
          client.ai.generations.create({
            bank_id: 'bank-1',
            knowledge_point_ids: ['kp-1'],
          }),
        command: 'create_generation',
        args: {
          request: {
            bank_id: 'bank-1',
            knowledge_point_ids: ['kp-1'],
          },
        },
      },
      {
        name: 'ai.generations.get',
        run: (client) => client.ai.generations.get('generation-1'),
        command: 'get_generation',
        args: { id: 'generation-1' },
      },
      {
        name: 'ai.generations.confirm',
        run: (client) =>
          client.ai.generations.confirm('generation-1', {
            question_ids: ['question-1'],
          }),
        command: 'confirm_generation',
        args: {
          generation_id: 'generation-1',
          request: { question_ids: ['question-1'] },
        },
      },
      {
        name: 'ai.generations.reject',
        run: (client) =>
          client.ai.generations.reject('generation-1', {
            question_ids: ['question-1'],
            reason: 'bad',
          }),
        command: 'reject_generation',
        args: {
          generation_id: 'generation-1',
          request: { question_ids: ['question-1'], reason: 'bad' },
        },
      },
      {
        name: 'questions.review',
        run: (client) =>
          client.questions.review('question-1', {
            expected_revision: 1,
            action: 'confirm',
          }),
        command: 'review_question',
        args: {
          id: 'question-1',
          request: { expected_revision: 1, action: 'confirm' },
        },
      },
      {
        name: 'questions.reviews',
        run: (client) => client.questions.reviews('question-1'),
        command: 'list_question_reviews',
        args: { id: 'question-1' },
      },
    ]

    for (const testCase of cases) {
      invokeMock.mockReset()
      invokeMock.mockResolvedValue({})
      const client = new TauriAqbClient()

      await testCase.run(client)

      if (testCase.args) {
        expect(
          invokeMock,
          testCase.name,
        ).toHaveBeenCalledWith(testCase.command, testCase.args)
      } else {
        expect(invokeMock, testCase.name).toHaveBeenCalledWith(testCase.command)
      }
    }
  })
})

describe('TauriAqbClient.jobs.subscribe', () => {
  it('polls get_job and list_job_logs and emits snapshots until terminal', async () => {
    const running = mockJob({
      id: 'job-1',
      status: 'running',
      progress: 40,
      updated_at: 100,
    })
    const succeeded = mockJob({
      id: 'job-1',
      status: 'succeeded',
      progress: 100,
      updated_at: 200,
    })
    let jobCalls = 0
    invokeMock.mockImplementation(async (command: string) => {
      if (command === 'get_job') {
        jobCalls += 1
        return jobCalls === 1 ? running : succeeded
      }
      if (command === 'list_job_logs') {
        return {
          items: [],
          total: 0,
          page: 1,
          page_size: 20,
        }
      }
      throw new Error(`unexpected command ${command}`)
    })
    const onEvent = vi.fn()
    const promise = new TauriAqbClient().jobs.subscribe('job-1', {
      onEvent,
    })

    await vi.waitFor(() => expect(onEvent).toHaveBeenCalledTimes(2), {
      timeout: 2_500,
    })
    await promise
    expect(jobCalls).toBe(2)
    expect(invokeMock).toHaveBeenCalledWith('get_job', { id: 'job-1' })
    expect(invokeMock).toHaveBeenCalledWith('list_job_logs', {
      id: 'job-1',
      page: 1,
      page_size: 20,
    })
    expect(onEvent.mock.calls[0]?.[0]).toMatchObject({
      type: 'snapshot',
      snapshot: {
        job: { id: 'job-1', status: 'running', progress: 40 },
      },
    })
    expect(onEvent.mock.calls[1]?.[0]).toMatchObject({
      type: 'snapshot',
      snapshot: {
        job: { id: 'job-1', status: 'succeeded', progress: 100 },
      },
    })
  })
})
