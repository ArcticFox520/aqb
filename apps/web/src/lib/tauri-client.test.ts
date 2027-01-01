import { beforeEach, describe, expect, it, vi } from 'vitest'

const invokeMock = vi.hoisted(() => vi.fn())

vi.mock('@tauri-apps/api/core', () => ({
  invoke: invokeMock,
}))

import { TauriAqbClient } from './tauri-client'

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
