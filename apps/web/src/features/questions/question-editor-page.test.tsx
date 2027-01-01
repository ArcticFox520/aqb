import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { Route, Routes } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'
import { AqbClientError } from '@/lib/api-contract'
import type { UpdateQuestion } from '@/lib/contracts/content'
import {
  makeMockClient,
  mockDocument,
  mockQuestion,
  mockQuestionBank,
} from '@/test/mock-client'
import { renderWithClient } from '@/test/render'
import { QuestionEditorPage } from './question-editor-page'

function renderCreate(create = vi.fn().mockResolvedValue(mockQuestion())) {
  const client = makeMockClient({
    questionBanks: {
      list: vi
        .fn()
        .mockResolvedValue({ items: [mockQuestionBank()], total: 1 }),
    },
    questions: { create },
  })
  renderWithClient(<QuestionEditorPage />, client, {
    initialEntries: ['/questions/new'],
  })
  return create
}

async function waitForForm() {
  await screen.findByLabelText('题干')
}

async function fillOption(index: number, text: string) {
  await userEvent.type(screen.getByLabelText(`选项 ${index} 文本`), text)
}

describe('QuestionEditorPage', () => {
  it('switches type-specific fields and clears stale answer state', async () => {
    renderCreate()
    await waitForForm()

    expect(screen.getByLabelText('选项 1 文本')).toBeInTheDocument()
    await fillOption(1, 'Old option')

    await userEvent.selectOptions(screen.getByLabelText('题型'), 'true_false')
    expect(screen.queryByLabelText('选项 1 文本')).not.toBeInTheDocument()
    expect(screen.getByLabelText('正确答案')).toHaveValue('true')

    await userEvent.selectOptions(
      screen.getByLabelText('题型'),
      'multiple_choice',
    )
    expect(await screen.findByLabelText('选项 1 文本')).toHaveValue('')
    expect(
      screen.getByRole('checkbox', { name: '选择答案 A' }),
    ).not.toBeChecked()
  })

  it('submits single_choice payload', async () => {
    const create = renderCreate()
    await waitForForm()
    await userEvent.type(screen.getByLabelText('题干'), 'Single question')
    await fillOption(1, 'Alpha')
    await fillOption(2, 'Beta')
    await userEvent.selectOptions(screen.getByLabelText('正确答案'), 'A')
    await userEvent.click(screen.getByRole('button', { name: '保存' }))

    await waitFor(() =>
      expect(create).toHaveBeenCalledWith(
        expect.objectContaining({
          bank_id: 'bank-1',
          type: 'single_choice',
          stem: 'Single question',
          options: [
            { key: 'A', text: 'Alpha' },
            { key: 'B', text: 'Beta' },
          ],
          answer_json: 'A',
          reference_answer: null,
        }),
      ),
    )
  })

  it('submits multiple_choice payload', async () => {
    const create = renderCreate()
    await waitForForm()
    await userEvent.selectOptions(
      screen.getByLabelText('题型'),
      'multiple_choice',
    )
    await screen.findByLabelText('选项 1 文本')
    await userEvent.type(screen.getByLabelText('题干'), 'Multiple question')
    await fillOption(1, 'Alpha')
    await fillOption(2, 'Beta')
    await userEvent.click(
      screen.getByRole('checkbox', { name: '选择答案 A' }),
    )
    await userEvent.click(
      screen.getByRole('checkbox', { name: '选择答案 B' }),
    )
    await userEvent.click(screen.getByRole('button', { name: '保存' }))

    await waitFor(() =>
      expect(create).toHaveBeenCalledWith(
        expect.objectContaining({
          type: 'multiple_choice',
          stem: 'Multiple question',
          answer_json: ['A', 'B'],
        }),
      ),
    )
  })

  it('submits true_false payload', async () => {
    const create = renderCreate()
    await waitForForm()
    await userEvent.selectOptions(screen.getByLabelText('题型'), 'true_false')
    await userEvent.type(screen.getByLabelText('题干'), 'True false question')
    await userEvent.selectOptions(screen.getByLabelText('正确答案'), 'false')
    await userEvent.click(screen.getByRole('button', { name: '保存' }))

    await waitFor(() =>
      expect(create).toHaveBeenCalledWith(
        expect.objectContaining({
          type: 'true_false',
          stem: 'True false question',
          options: [],
          answer_json: false,
          reference_answer: null,
        }),
      ),
    )
  })

  it('submits fill_blank payload', async () => {
    const create = renderCreate()
    await waitForForm()
    await userEvent.selectOptions(screen.getByLabelText('题型'), 'fill_blank')
    await userEvent.type(screen.getByLabelText('题干'), 'Fill blank question')
    await userEvent.type(screen.getByLabelText('填空 1'), 'one')
    await userEvent.click(screen.getByRole('button', { name: '添加填空' }))
    await userEvent.type(screen.getByLabelText('填空 2'), 'two')
    await userEvent.click(screen.getByRole('button', { name: '保存' }))

    await waitFor(() =>
      expect(create).toHaveBeenCalledWith(
        expect.objectContaining({
          type: 'fill_blank',
          options: [],
          answer_json: ['one', 'two'],
          reference_answer: null,
        }),
      ),
    )
  })

  it('prunes stale multiple-choice answers when removing an option', async () => {
    const create = renderCreate()
    await waitForForm()
    await userEvent.selectOptions(
      screen.getByLabelText('题型'),
      'multiple_choice',
    )
    await screen.findByLabelText('选项 1 文本')
    await userEvent.type(screen.getByLabelText('题干'), 'Remove option')
    await fillOption(1, 'Alpha')
    await fillOption(2, 'Beta')
    await userEvent.click(screen.getByRole('button', { name: '添加选项' }))
    await fillOption(3, 'Gamma')
    await userEvent.click(
      screen.getByRole('checkbox', { name: '选择答案 A' }),
    )
    await userEvent.click(
      screen.getByRole('checkbox', { name: '选择答案 B' }),
    )
    await userEvent.click(screen.getByRole('button', { name: '删除选项 2' }))
    await userEvent.click(screen.getByRole('button', { name: '保存' }))

    await waitFor(() =>
      expect(create).toHaveBeenCalledWith(
        expect.objectContaining({
          type: 'multiple_choice',
          answer_json: ['A'],
          options: [
            { key: 'A', text: 'Alpha' },
            { key: 'C', text: 'Gamma' },
          ],
        }),
      ),
    )
  })

  it('drops stale multiple-choice answers when an option key changes', async () => {
    const create = renderCreate()
    await waitForForm()
    await userEvent.selectOptions(
      screen.getByLabelText('题型'),
      'multiple_choice',
    )
    await screen.findByLabelText('选项 1 文本')
    await userEvent.type(screen.getByLabelText('题干'), 'Rename option')
    await fillOption(1, 'Alpha')
    await fillOption(2, 'Beta')
    await userEvent.click(
      screen.getByRole('checkbox', { name: '选择答案 A' }),
    )
    await userEvent.click(
      screen.getByRole('checkbox', { name: '选择答案 B' }),
    )
    const secondKey = screen.getByLabelText('选项 2 key')
    await userEvent.clear(secondKey)
    await userEvent.type(secondKey, 'C')
    await userEvent.click(screen.getByRole('button', { name: '保存' }))

    await waitFor(() =>
      expect(create).toHaveBeenCalledWith(
        expect.objectContaining({
          type: 'multiple_choice',
          answer_json: ['A'],
          options: [
            { key: 'A', text: 'Alpha' },
            { key: 'C', text: 'Beta' },
          ],
        }),
      ),
    )
  })

  it('submits subjective reference answer', async () => {
    const create = renderCreate()
    await waitForForm()
    await userEvent.selectOptions(
      screen.getByLabelText('题型'),
      'short_answer',
    )
    await userEvent.type(screen.getByLabelText('题干'), 'Short question')
    await userEvent.type(screen.getByLabelText('参考答案'), 'Reference text')
    await userEvent.click(screen.getByRole('button', { name: '保存' }))

    await waitFor(() =>
      expect(create).toHaveBeenCalledWith(
        expect.objectContaining({
          type: 'short_answer',
          options: [],
          answer_json: null,
          reference_answer: 'Reference text',
        }),
      ),
    )
  })

  it('blocks invalid choices and empty subjective reference', async () => {
    const create = renderCreate()
    await waitForForm()
    await userEvent.type(screen.getByLabelText('题干'), 'Invalid choice')
    await fillOption(1, 'Alpha')
    await userEvent.click(screen.getByRole('button', { name: '删除选项 2' }))
    await userEvent.selectOptions(screen.getByLabelText('正确答案'), 'A')
    await userEvent.click(screen.getByRole('button', { name: '保存' }))

    expect(
      await screen.findByText('选择题至少需要两个选项'),
    ).toBeInTheDocument()
    expect(create).not.toHaveBeenCalled()
  })

  it('blocks empty subjective reference', async () => {
    const create = renderCreate()
    await waitForForm()
    await userEvent.selectOptions(
      screen.getByLabelText('题型'),
      'short_answer',
    )
    await userEvent.type(screen.getByLabelText('题干'), 'No reference')
    await userEvent.click(screen.getByRole('button', { name: '保存' }))

    expect(
      await screen.findByText('主观题必须填写参考答案'),
    ).toBeInTheDocument()
    expect(create).not.toHaveBeenCalled()
  })

  it('edits a question with expected revision', async () => {
    const question = mockQuestion({
      id: 'q-1',
      revision: 5,
      type: 'single_choice',
      stem: 'Original',
      options: [
        { key: 'A', text: 'Alpha' },
        { key: 'B', text: 'Beta' },
      ],
      answer_json: 'A',
    })
    const get = vi.fn().mockResolvedValue(question)
    const update = vi.fn().mockResolvedValue({ ...question, revision: 6 })
    renderWithClient(
      <Routes>
        <Route
          path="/questions/:id/edit"
          element={<QuestionEditorPage />}
        />
        <Route path="/questions/:id" element={<div>详情</div>} />
      </Routes>,
      makeMockClient({ questions: { get, update } }),
      { initialEntries: ['/questions/q-1/edit'] },
    )

    const stem = await screen.findByLabelText('题干')
    expect(stem).toHaveValue('Original')
    await userEvent.clear(stem)
    await userEvent.type(stem, 'Updated')
    await userEvent.click(screen.getByRole('button', { name: '保存' }))

    await waitFor(() =>
      expect(update).toHaveBeenCalledWith(
        'q-1',
        expect.objectContaining({
          expected_revision: 5,
          type: 'single_choice',
          stem: 'Updated',
          answer_json: 'A',
        }),
      ),
    )
  })

  it('edits a reference-only fill_blank question unchanged', async () => {
    const question = mockQuestion({
      id: 'q-fill',
      revision: 2,
      type: 'fill_blank',
      stem: 'Reference only',
      options: [],
      answer_json: null,
      reference_answer: '参考答案',
    })
    const get = vi.fn().mockResolvedValue(question)
    const update = vi.fn().mockResolvedValue({ ...question, revision: 3 })
    renderWithClient(
      <Routes>
        <Route
          path="/questions/:id/edit"
          element={<QuestionEditorPage />}
        />
        <Route path="/questions/:id" element={<div>详情</div>} />
      </Routes>,
      makeMockClient({ questions: { get, update } }),
      { initialEntries: ['/questions/q-fill/edit'] },
    )

    expect(await screen.findByLabelText('题干')).toHaveValue('Reference only')
    expect(screen.queryByLabelText('填空 1')).not.toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: '保存' }))

    await waitFor(() =>
      expect(update).toHaveBeenCalledWith(
        'q-fill',
        expect.objectContaining({
          expected_revision: 2,
          type: 'fill_blank',
          answer_json: null,
          reference_answer: '参考答案',
        }),
      ),
    )
  })

  it('refreshes the question and shows the message on 409 conflict', async () => {
    const original = mockQuestion({
      id: 'q-1',
      revision: 5,
      type: 'single_choice',
      stem: 'Original',
      options: [
        { key: 'A', text: 'Alpha' },
        { key: 'B', text: 'Beta' },
      ],
      answer_json: 'A',
    })
    const refreshed = {
      ...original,
      revision: 6,
      stem: 'Server version',
    }
    let getCalls = 0
    const get = vi.fn(async () => {
      getCalls += 1
      return getCalls === 1 ? original : refreshed
    })
    const update = vi
      .fn()
      .mockRejectedValue(
        new AqbClientError('记录已被更新，请刷新后重试', {
          code: 40901,
          status: 409,
        }),
      )
    renderWithClient(
      <Routes>
        <Route
          path="/questions/:id/edit"
          element={<QuestionEditorPage />}
        />
        <Route path="/questions/:id" element={<div>详情</div>} />
      </Routes>,
      makeMockClient({ questions: { get, update } }),
      { initialEntries: ['/questions/q-1/edit'] },
    )

    const stem = await screen.findByLabelText('题干')
    expect(stem).toHaveValue('Original')
    await userEvent.clear(stem)
    await userEvent.type(stem, 'My change')
    await userEvent.click(screen.getByRole('button', { name: '保存' }))

    expect(
      await screen.findByText('记录已被更新，请刷新后重试'),
    ).toBeInTheDocument()
    await waitFor(() =>
      expect(screen.getByLabelText('题干')).toHaveValue('Server version'),
    )
    expect(get.mock.calls.length).toBeGreaterThanOrEqual(2)
  })

  it('submits create with source document, pages and excerpt', async () => {
    const create = vi.fn().mockResolvedValue(mockQuestion())
    renderWithClient(
      <QuestionEditorPage />,
      makeMockClient({
        questionBanks: {
          list: vi
            .fn()
            .mockResolvedValue({ items: [mockQuestionBank()], total: 1 }),
        },
        documents: {
          list: vi.fn().mockResolvedValue({
            items: [
              mockDocument({
                id: 'document-1',
                title: 'Source Doc',
                page_count: 4,
              }),
            ],
            total: 1,
            page: 1,
            page_size: 100,
          }),
        },
        questions: { create },
      }),
      { initialEntries: ['/questions/new'] },
    )
    await waitForForm()
    const sourceSelect = screen.getByLabelText('来源资料')
    await waitFor(() =>
      expect(
        within(sourceSelect).getByRole('option', {
          name: /Source Doc/,
        }),
      ).toBeInTheDocument(),
    )
    await userEvent.selectOptions(sourceSelect, 'document-1')
    await userEvent.type(screen.getByLabelText('来源页码'), '3, 1 3')
    await userEvent.type(screen.getByLabelText('来源摘录'), 'Excerpt')
    await userEvent.selectOptions(screen.getByLabelText('题型'), 'true_false')
    await userEvent.type(screen.getByLabelText('题干'), 'Sourced question')
    await userEvent.click(screen.getByRole('button', { name: '保存' }))

    await waitFor(() =>
      expect(create).toHaveBeenCalledWith(
        expect.objectContaining({
          stem: 'Sourced question',
          source_document_id: 'document-1',
          source_page_numbers: [1, 3],
          source_excerpt: 'Excerpt',
        }),
      ),
    )
  })

  it('validates source page format and document page range', async () => {
    const create = vi.fn().mockResolvedValue(mockQuestion())
    renderWithClient(
      <QuestionEditorPage />,
      makeMockClient({
        questionBanks: {
          list: vi
            .fn()
            .mockResolvedValue({ items: [mockQuestionBank()], total: 1 }),
        },
        documents: {
          list: vi.fn().mockResolvedValue({
            items: [
              mockDocument({
                id: 'document-1',
                title: 'Source Doc',
                page_count: 2,
              }),
            ],
            total: 1,
            page: 1,
            page_size: 100,
          }),
        },
        questions: { create },
      }),
      { initialEntries: ['/questions/new'] },
    )
    await waitForForm()
    await screen.findByRole('option', { name: /Source Doc/ })
    await userEvent.selectOptions(
      screen.getByLabelText('来源资料'),
      'document-1',
    )
    await userEvent.selectOptions(screen.getByLabelText('题型'), 'true_false')
    await userEvent.type(screen.getByLabelText('题干'), 'Page range')
    const pages = screen.getByLabelText('来源页码')
    await userEvent.type(pages, '3')
    await userEvent.click(screen.getByRole('button', { name: '保存' }))
    expect(
      await screen.findByText('来源页码必须在来源资料的页数范围内'),
    ).toBeInTheDocument()
    expect(create).not.toHaveBeenCalled()

    await userEvent.clear(pages)
    await userEvent.type(pages, 'abc')
    await userEvent.click(screen.getByRole('button', { name: '保存' }))
    expect(
      await screen.findByText('来源页码必须是正整数，用逗号或空格分隔'),
    ).toBeInTheDocument()
    expect(create).not.toHaveBeenCalled()
  })

  it('keeps edit mode source read-only and omits source from update payload', async () => {
    const question = mockQuestion({
      id: 'q-1',
      revision: 5,
      type: 'true_false',
      stem: 'Original',
      answer_json: true,
      source: {
        document_id: 'doc-1',
        page_numbers: [1, 2],
        snapshot: {
          document_id: 'doc-1',
          title: 'Doc Title',
          original_filename: 'doc.pdf',
          page_numbers: [1, 2],
        },
        excerpt: 'Excerpt',
      },
    })
    const update = vi.fn(
      async (_id: string, _request: UpdateQuestion) => {
        void _id
        void _request
        return {
          ...question,
          revision: 6,
        }
      },
    )
    renderWithClient(
      <Routes>
        <Route
          path="/questions/:id/edit"
          element={<QuestionEditorPage />}
        />
        <Route path="/questions/:id" element={<div>详情</div>} />
      </Routes>,
      makeMockClient({ questions: { get: vi.fn(async () => question), update } }),
      { initialEntries: ['/questions/q-1/edit'] },
    )
    const stem = await screen.findByLabelText('题干')
    expect(screen.getByText('来源（只读）')).toBeInTheDocument()
    expect(
      screen.getByText(/来源资料：Doc Title/),
    ).toBeInTheDocument()
    expect(screen.queryByLabelText('来源资料')).not.toBeInTheDocument()
    expect(screen.queryByLabelText('来源页码')).not.toBeInTheDocument()

    await userEvent.clear(stem)
    await userEvent.type(stem, 'Updated')
    await userEvent.click(screen.getByRole('button', { name: '保存' }))
    await waitFor(() => expect(update).toHaveBeenCalledTimes(1))
    const request = update.mock.calls[0]?.[1] as UpdateQuestion
    expect(request).not.toHaveProperty('source_document_id')
    expect(request).not.toHaveProperty('source_page_numbers')
    expect(request).not.toHaveProperty('source_excerpt')
  })
})
