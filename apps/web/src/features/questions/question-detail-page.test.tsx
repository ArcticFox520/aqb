import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { Route, Routes } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'
import { AqbClientError } from '@/lib/api-contract'
import type { ReviewQuestion } from '@/lib/contracts/content'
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

  it('shows AI review actions and confirms a pending question', async () => {
    let current = sampleQuestion({
      review_status: 'pending_review',
      ai_generated: true,
      created_via: 'ai',
      revision: 5,
      rejected_reason: null,
    })
    const question = current
    const get = vi.fn(async () => current)
    const review = vi.fn(
      async (_id: string, _request: ReviewQuestion) => {
        void _id
        void _request
        current = {
          ...question,
          review_status: 'approved',
          revision: 6,
          reviewed_at: 123,
        }
        return current
      },
    )
    const reviews = vi.fn(async () => [
      {
        id: 'review-1',
        question_id: 'q-1',
        action: 'confirm' as const,
        from_status: 'pending_review' as const,
        to_status: 'approved' as const,
        reason: null,
        created_at: 1000,
      },
    ])
    renderDetail(
      makeMockClient({
        questions: {
          get,
          versions: vi.fn().mockResolvedValue({ items: [], total: 0 }),
          review,
          reviews,
        },
      }),
    )
    expect(
      await screen.findByRole('region', { name: 'AI 审核' }),
    ).toBeInTheDocument()
    expect(screen.getByText('待审核')).toBeInTheDocument()
    expect(
      await screen.findByText(/确认通过：待审核 → 已通过/),
    ).toBeInTheDocument()

    await userEvent.click(
      screen.getByRole('button', { name: '确认通过' }),
    )
    await waitFor(() =>
      expect(review).toHaveBeenCalledWith('q-1', {
        expected_revision: 5,
        action: 'confirm',
        reason: null,
      }),
    )
    await waitFor(() =>
      expect(screen.queryByRole('button', { name: '确认通过' })).not.toBeInTheDocument(),
    )
    expect(screen.getByText('已通过')).toBeInTheDocument()
    expect(get.mock.calls.length).toBeGreaterThan(1)
    expect(reviews.mock.calls.length).toBeGreaterThan(1)
  })

  it('requires a reject reason before rejecting a pending AI question', async () => {
    const question = sampleQuestion({
      review_status: 'pending_review',
      ai_generated: true,
      created_via: 'ai',
      revision: 5,
    })
    const review = vi.fn(
      async (_id: string, _request: ReviewQuestion) => {
        void _id
        void _request
        return {
        ...question,
        review_status: 'rejected' as const,
        rejected_reason: '需要补充解析',
        revision: 6,
        }
      },
    )
    renderDetail(
      makeMockClient({
        questions: {
          get: vi.fn(async () => question),
          versions: vi.fn().mockResolvedValue({ items: [], total: 0 }),
          review,
          reviews: vi.fn(async () => []),
        },
      }),
    )
    await screen.findByRole('region', { name: 'AI 审核' })
    await userEvent.click(screen.getByRole('button', { name: '驳回' }))
    const dialog = await screen.findByRole('dialog')
    await userEvent.click(
      within(dialog).getByRole('button', { name: '驳回' }),
    )
    expect(
      await within(dialog).findByText('驳回原因不能为空'),
    ).toBeInTheDocument()
    expect(review).not.toHaveBeenCalled()

    await userEvent.type(
      within(dialog).getByLabelText('驳回原因'),
      '需要补充解析',
    )
    await userEvent.click(
      within(dialog).getByRole('button', { name: '驳回' }),
    )
    await waitFor(() =>
      expect(review).toHaveBeenCalledWith('q-1', {
        expected_revision: 5,
        action: 'reject',
        reason: '需要补充解析',
      }),
    )
    await waitFor(() =>
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument(),
    )
  })

  it('shows rejected reason and review history', async () => {
    const question = sampleQuestion({
      review_status: 'rejected',
      ai_generated: true,
      rejected_reason: '题意不清',
    })
    renderDetail(
      makeMockClient({
        questions: {
          get: vi.fn(async () => question),
          versions: vi.fn().mockResolvedValue({ items: [], total: 0 }),
          reviews: vi.fn(async () => [
            {
              id: 'review-1',
              question_id: 'q-1',
              action: 'reject' as const,
              from_status: 'pending_review' as const,
              to_status: 'rejected' as const,
              reason: '题意不清',
              created_at: 1000,
            },
          ]),
        },
      }),
    )
    expect(
      await screen.findByText('驳回原因：题意不清'),
    ).toBeInTheDocument()
    expect(
      await screen.findByText(/驳回：待审核 → 已驳回/),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole('region', { name: 'AI 审核' }),
    ).not.toBeInTheDocument()
  })
})
