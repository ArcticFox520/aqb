import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { Route, Routes } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'
import { AqbClientError } from '@/lib/api-contract'
import {
  makeMockClient,
  mockCategory,
  mockQuestion,
  mockQuestionBank,
  mockQuestionVersion,
} from '@/test/mock-client'
import { renderWithClient } from '@/test/render'
import { QuestionDetailPage } from './question-detail-page'

const bank = mockQuestionBank({ id: 'bank-1', name: 'Bank' })
const category = mockCategory({
  id: 'category-1',
  bank_id: 'bank-1',
  name: 'Category',
})

function sampleQuestion(overrides: Partial<ReturnType<typeof mockQuestion>> = {}) {
  return mockQuestion({
    id: 'q-1',
    bank_id: 'bank-1',
    category_id: 'category-1',
    type: 'single_choice',
    stem: 'Detail Question',
    options: [
      { key: 'A', text: 'Alpha' },
      { key: 'B', text: 'Beta' },
    ],
    answer_json: 'A',
    reference_answer: 'Reference',
    explanation: 'Because',
    difficulty: 'hard',
    default_score: 2,
    scoring_rubric: [{ point: 'Core', score: 2, description: 'Desc' }],
    review_status: 'approved',
    status: 'active',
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
    knowledge_points: [{ id: 'kp-1', name: 'Point', is_primary: true }],
    tags: [{ id: 'tag-1', name: 'Tag' }],
    current_version_no: 2,
    revision: 4,
    ...overrides,
  })
}

function sampleVersions() {
  const base = mockQuestionVersion()
  return {
    items: [
      mockQuestionVersion({
        id: 'version-2',
        question_id: 'q-1',
        version_no: 2,
        change_type: 'edit',
        change_note: 'Updated',
        snapshot: { ...base.snapshot, stem: 'Version Two Stem' },
      }),
      mockQuestionVersion({
        id: 'version-1',
        question_id: 'q-1',
        version_no: 1,
        change_type: 'create',
        snapshot: { ...base.snapshot, stem: 'Version One Stem' },
      }),
    ],
    total: 2,
  }
}

function renderDetail(client: ReturnType<typeof makeMockClient>) {
  return renderWithClient(
    <Routes>
      <Route path="/questions/:id" element={<QuestionDetailPage />} />
    </Routes>,
    client,
    { initialEntries: ['/questions/q-1'] },
  )
}

describe('QuestionDetailPage', () => {
  it('shows content, source snapshot, versions and restores a version', async () => {
    const question = sampleQuestion()
    const get = vi.fn().mockResolvedValue(question)
    const versions = vi.fn().mockResolvedValue(sampleVersions())
    const restoreVersion = vi
      .fn()
      .mockResolvedValue({ ...question, revision: 5, current_version_no: 3 })
    renderDetail(
      makeMockClient({
        questionBanks: {
          list: vi
            .fn()
            .mockResolvedValue({ items: [bank], total: 1 }),
        },
        categories: {
          list: vi
            .fn()
            .mockResolvedValue({ items: [category], total: 1 }),
        },
        questions: { get, versions, restoreVersion },
      }),
    )

    expect(
      await screen.findByRole('heading', {
        level: 2,
        name: 'Detail Question',
      }),
    ).toBeInTheDocument()
    expect(await screen.findByText('题库：Bank')).toBeInTheDocument()
    expect(await screen.findByText('分类：Category')).toBeInTheDocument()
    expect(screen.getByText('当前版本 v2')).toBeInTheDocument()
    expect(screen.getAllByText('A. Alpha').length).toBeGreaterThan(0)
    expect(screen.getByText('B. Beta')).toBeInTheDocument()
    expect(screen.getByText('Reference')).toBeInTheDocument()
    expect(screen.getByText('Because')).toBeInTheDocument()
    expect(screen.getByText('Core（2 分）：Desc')).toBeInTheDocument()
    expect(screen.getByText('Tag')).toBeInTheDocument()
    expect(screen.getByText('Point（主）')).toBeInTheDocument()

    expect(screen.getByText('来源资料：Doc Title')).toBeInTheDocument()
    expect(screen.getByText('原始文件：doc.pdf')).toBeInTheDocument()
    expect(screen.getByText('资料 ID：doc-1')).toBeInTheDocument()
    expect(screen.getByText('页码：1, 2')).toBeInTheDocument()
    expect(screen.getByText('来源摘录：Excerpt')).toBeInTheDocument()

    expect(await screen.findByText('版本 2')).toBeInTheDocument()
    const versionOrder = Array.from(
      document.querySelectorAll('[data-version-no]'),
    ).map((element) => element.getAttribute('data-version-no'))
    expect(versionOrder).toEqual(['2', '1'])

    await userEvent.click(
      screen.getByRole('button', { name: '恢复版本 1' }),
    )
    const dialog = await screen.findByRole('alertdialog')
    expect(within(dialog).getByText('恢复版本')).toBeInTheDocument()
    await userEvent.click(within(dialog).getByRole('button', { name: '恢复' }))

    await waitFor(() =>
      expect(restoreVersion).toHaveBeenCalledWith('q-1', 1, 4),
    )
    await waitFor(() =>
      expect(get.mock.calls.length).toBeGreaterThan(1),
    )
    await waitFor(() =>
      expect(versions.mock.calls.length).toBeGreaterThan(1),
    )
  })

  it('archives an active question with expected revision', async () => {
    const question = sampleQuestion()
    const remove = vi.fn().mockResolvedValue(undefined)
    renderDetail(
      makeMockClient({
        questions: {
          get: vi.fn().mockResolvedValue(question),
          versions: vi.fn().mockResolvedValue(sampleVersions()),
          delete: remove,
        },
      }),
    )

    expect(
      await screen.findByRole('heading', {
        level: 2,
        name: 'Detail Question',
      }),
    ).toBeInTheDocument()
    await userEvent.click(
      screen.getByRole('button', { name: '归档题目' }),
    )
    const dialog = await screen.findByRole('alertdialog')
    await userEvent.click(within(dialog).getByRole('button', { name: '归档' }))

    await waitFor(() => expect(remove).toHaveBeenCalledWith('q-1', 4))
  })

  it('shows a restore button for deleted questions', async () => {
    const question = sampleQuestion({
      revision: 7,
      status: 'archived',
      deleted_at: 123,
    })
    const restore = vi
      .fn()
      .mockResolvedValue({ ...question, deleted_at: null, revision: 8 })
    renderDetail(
      makeMockClient({
        questions: {
          get: vi.fn().mockResolvedValue(question),
          versions: vi.fn().mockResolvedValue(sampleVersions()),
          restore,
        },
      }),
    )

    expect(
      await screen.findByRole('heading', {
        level: 2,
        name: 'Detail Question',
      }),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole('link', { name: '编辑题目' }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole('button', { name: '归档题目' }),
    ).not.toBeInTheDocument()
    await userEvent.click(
      screen.getByRole('button', { name: '恢复题目' }),
    )
    await waitFor(() => expect(restore).toHaveBeenCalledWith('q-1', 7))
  })

  it('shows a missing source snapshot notice', async () => {
    const question = sampleQuestion({
      source: {
        document_id: 'doc-1',
        page_numbers: [1],
        snapshot: null,
        excerpt: null,
      },
    })
    renderDetail(
      makeMockClient({
        questions: {
          get: vi.fn().mockResolvedValue(question),
          versions: vi.fn().mockResolvedValue({ items: [], total: 0 }),
        },
      }),
    )

    expect(
      await screen.findByText('来源资料：doc-1（来源快照缺失）'),
    ).toBeInTheDocument()
  })

  it('shows the error state when the question is missing', async () => {
    renderDetail(
      makeMockClient({
        questions: {
          get: vi
            .fn()
            .mockRejectedValue(
              new AqbClientError('题目不存在', {
                code: 40401,
                status: 404,
              }),
            ),
          versions: vi.fn().mockResolvedValue({ items: [], total: 0 }),
        },
      }),
    )

    expect(
      await screen.findByText('题目不存在'),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', { level: 1, name: '题目详情' }),
    ).toBeInTheDocument()
  })
})
