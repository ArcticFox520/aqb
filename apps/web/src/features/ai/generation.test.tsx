import { Route, Routes } from 'react-router-dom'
import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { AqbClientError } from '@/lib/api-contract'
import type {
  CreateGeneration,
  CreateKnowledgeExtraction,
  GenerationDetail,
  GenerationDetailResponse,
  GenerationFilter,
  GenerationItem,
  GenerationReviewRequest,
} from '@/lib/contracts/ai'
import type { Job } from '@/lib/contracts/jobs'
import {
  makeMockClient,
  mockAiBindings,
  mockAiModel,
  mockCategory,
  mockCreateGenerationResult,
  mockDocument,
  mockGenerationDetail,
  mockGenerationReviewResult,
  mockGeneration,
  mockJob,
  mockJobLog,
  mockKnowledgePoint,
  mockQuestionBank,
} from '@/test/mock-client'
import { renderWithClient } from '@/test/render'
import { GeneratePage } from './generate-page'
import { GenerationDetailPage } from './generation-detail-page'
import { GenerationsPage } from './generations-page'

const bank = mockQuestionBank({ id: 'bank-1', name: 'Bank' })
const sourceDocument = mockDocument({
  id: 'document-1',
  bank_id: 'bank-1',
  title: 'Source Document',
  page_count: 4,
  parsed_page_count: 4,
})
const point = mockKnowledgePoint({
  id: 'kp-1',
  bank_id: 'bank-1',
  name: 'Point',
  status: 'active',
})
const category = mockCategory({
  id: 'category-1',
  bank_id: 'bank-1',
  name: 'Chapter',
})
const model = mockAiModel({
  id: 'model-1',
  model_name: 'gpt-x',
  display_name: 'GPT X',
  enabled: true,
})

function generationClient(
  overrides: Parameters<typeof makeMockClient>[0] = {},
) {
  const aiOverrides = overrides.ai
  return makeMockClient({
    questionBanks: {
      list: vi.fn(async () => ({ items: [bank], total: 1 })),
      ...overrides.questionBanks,
    },
    categories: {
      list: vi.fn(async () => ({ items: [category], total: 1 })),
      ...overrides.categories,
    },
    knowledgePoints: {
      list: vi.fn(async () => ({ items: [point], total: 1 })),
      ...overrides.knowledgePoints,
    },
    documents: {
      list: vi.fn(async () => ({
        items: [sourceDocument],
        total: 1,
        page: 1,
        page_size: 100,
      })),
      ...overrides.documents,
    },
    jobs: overrides.jobs,
    ai: {
      ...aiOverrides,
      bindings: {
        get: vi.fn(async () =>
          mockAiBindings({
            bindings: {
              knowledge_extraction: null,
              question_generation: null,
            },
            models: [model],
          }),
        ),
        ...aiOverrides?.bindings,
      },
    },
  })
}

function renderGenerate(
  client: ReturnType<typeof makeMockClient>,
  initialEntry = '/generate',
) {
  return renderWithClient(
    <Routes>
      <Route path="/generate" element={<GeneratePage />} />
      <Route
        path="/generations/:id"
        element={<div>生成详情页</div>}
      />
    </Routes>,
    client,
    { initialEntries: [initialEntry] },
  )
}

function renderList(client: ReturnType<typeof makeMockClient>) {
  return renderWithClient(
    <Routes>
      <Route path="/generations" element={<GenerationsPage />} />
    </Routes>,
    client,
    { initialEntries: ['/generations'] },
  )
}

function renderDetail(
  client: ReturnType<typeof makeMockClient>,
  path = '/generations/generation-1',
) {
  return renderWithClient(
    <Routes>
      <Route
        path="/generations/:id"
        element={<GenerationDetailPage />}
      />
    </Routes>,
    client,
    { initialEntries: [path] },
  )
}

function mockItem(
  overrides: Partial<GenerationItem> = {},
): GenerationItem {
  return {
    id: 'item-1',
    generation_id: 'generation-1',
    item_index: 0,
    question_id: 'q-1',
    question_snapshot: {
      type: 'single_choice',
      stem: 'Generated One',
      difficulty: 'medium',
    },
    review_status: 'pending_review',
    validation_warnings: null,
    created_at: 0,
    reviewed_at: null,
    rejected_reason: null,
    ...overrides,
  }
}

function makeDetail(
  overrides: Partial<GenerationDetail> = {},
  job: Job | null = mockJob(),
): GenerationDetailResponse {
  return { ...mockGenerationDetail(overrides), job }
}

function lastGenerationFilter(
  list: ReturnType<typeof vi.fn>,
): GenerationFilter {
  const calls = list.mock.calls
  return calls[calls.length - 1]?.[0] as GenerationFilter
}

async function findForm(name: string) {
  return screen.findByRole('form', { name })
}

describe('GeneratePage', () => {
  it('shows question generation defaults and prefilled source query', async () => {
    renderGenerate(generationClient(), '/generate?document_id=document-1')
    const form = await findForm('题目生成表单')

    expect(within(form).getByLabelText('题库')).toHaveValue('bank-1')
    expect(within(form).getByLabelText('资料')).toHaveValue('document-1')
    expect(within(form).getByLabelText('数量（1-50）')).toHaveValue(10)
    expect(within(form).getByLabelText('难度')).toHaveValue('medium')
    expect(within(form).getByLabelText('模型覆盖')).toHaveValue('')
    for (const label of ['单选题', '多选题', '判断题', '简答题']) {
      expect(
        within(form).getByRole('checkbox', { name: `题型 ${label}` }),
      ).toBeChecked()
    }
    for (const label of ['填空题', '计算题', '综合题']) {
      expect(
        within(form).getByRole('checkbox', { name: `题型 ${label}` }),
      ).not.toBeChecked()
    }
    expect(
      within(form).getByRole('checkbox', { name: '自动提取知识点' }),
    ).toBeChecked()
  })

  it('requires a document or knowledge point source', async () => {
    const create = vi.fn(async (_request: CreateGeneration) => {
      void _request
      return mockCreateGenerationResult()
    })
    renderGenerate(
      generationClient({ ai: { generations: { create } } }),
    )
    const form = await findForm('题目生成表单')
    await userEvent.click(
      within(form).getByRole('button', { name: '开始生成' }),
    )
    expect(
      await within(form).findByText('至少需要选择资料或知识点'),
    ).toBeInTheDocument()
    expect(create).not.toHaveBeenCalled()
  })

  it('rejects an out-of-range count', async () => {
    const create = vi.fn(async (_request: CreateGeneration) => {
      void _request
      return mockCreateGenerationResult()
    })
    renderGenerate(
      generationClient({ ai: { generations: { create } } }),
    )
    const form = await findForm('题目生成表单')
    await within(form).findByRole('option', {
      name: /Source Document/,
    })
    await userEvent.selectOptions(
      within(form).getByLabelText('资料'),
      'document-1',
    )
    const count = within(form).getByLabelText('数量（1-50）')
    await userEvent.clear(count)
    await userEvent.type(count, '51')
    await userEvent.click(
      within(form).getByRole('button', { name: '开始生成' }),
    )
    expect(
      await within(form).findByText('生成数量必须在 1 到 50 之间'),
    ).toBeInTheDocument()
    expect(create).not.toHaveBeenCalled()
  })

  it('submits the generation payload and navigates to detail', async () => {
    const create = vi.fn(async (_request: CreateGeneration) => {
      void _request
      return mockCreateGenerationResult({ generation_id: 'generation-9' })
    })
    renderGenerate(
      generationClient({ ai: { generations: { create } } }),
      '/generate?document_id=document-1',
    )
    const form = await findForm('题目生成表单')
    const pointCheckbox = await within(form).findByRole('checkbox', {
      name: '选择知识点 Point',
    })
    await userEvent.click(pointCheckbox)
    await within(form).findByRole('option', { name: 'Chapter' })
    await userEvent.selectOptions(
      within(form).getByLabelText('分类'),
      'category-1',
    )
    const count = within(form).getByLabelText('数量（1-50）')
    await userEvent.clear(count)
    await userEvent.type(count, '5')
    await userEvent.selectOptions(
      within(form).getByLabelText('难度'),
      'hard',
    )
    await within(form).findByRole('option', { name: 'GPT X（gpt-x）' })
    await userEvent.selectOptions(
      within(form).getByLabelText('模型覆盖'),
      'model-1',
    )
    await userEvent.click(
      within(form).getByRole('checkbox', { name: '题型 判断题' }),
    )
    await userEvent.click(
      within(form).getByRole('checkbox', { name: '题型 计算题' }),
    )
    await userEvent.type(
      within(form).getByLabelText('生成要求'),
      '重点出题',
    )
    await userEvent.click(
      within(form).getByRole('checkbox', { name: '自动提取知识点' }),
    )
    await userEvent.click(
      within(form).getByRole('button', { name: '开始生成' }),
    )

    await waitFor(() =>
      expect(create).toHaveBeenCalledWith({
        bank_id: 'bank-1',
        document_id: 'document-1',
        knowledge_point_ids: ['kp-1'],
        category_id: 'category-1',
        count: 5,
        question_types: [
          'single_choice',
          'multiple_choice',
          'short_answer',
          'calculation',
        ],
        difficulty: 'hard',
        model_id: 'model-1',
        instructions: '重点出题',
        auto_extract_knowledge: false,
      }),
    )
    expect(await screen.findByText('生成详情页')).toBeInTheDocument()
  })

  it('submits knowledge extraction with page range and model override', async () => {
    const create = vi.fn(async (_request: CreateKnowledgeExtraction) => {
      void _request
      return mockCreateGenerationResult({ generation_id: 'generation-9' })
    })
    renderGenerate(
      generationClient({
        ai: { knowledgeExtractions: { create } },
      }),
      '/generate?mode=extraction&document_id=document-1',
    )
    const form = await findForm('知识点提取表单')
    expect(within(form).getByLabelText('题库')).toHaveValue('bank-1')
    expect(within(form).getByLabelText('资料')).toHaveValue('document-1')
    await userEvent.type(within(form).getByLabelText('起始页'), '1')
    await userEvent.type(within(form).getByLabelText('结束页'), '3')
    await within(form).findByRole('option', { name: 'GPT X（gpt-x）' })
    await userEvent.selectOptions(
      within(form).getByLabelText('模型覆盖'),
      'model-1',
    )
    await userEvent.type(
      within(form).getByLabelText('提取要求'),
      '提取核心概念',
    )
    await userEvent.click(
      within(form).getByRole('button', { name: '开始提取' }),
    )
    await waitFor(() =>
      expect(create).toHaveBeenCalledWith({
        bank_id: 'bank-1',
        document_id: 'document-1',
        page_from: 1,
        page_to: 3,
        model_id: 'model-1',
        instructions: '提取核心概念',
      }),
    )
    expect(await screen.findByText('生成详情页')).toBeInTheDocument()
  })

  it('rejects an inverted extraction page range', async () => {
    const create = vi.fn(async (_request: CreateKnowledgeExtraction) => {
      void _request
      return mockCreateGenerationResult()
    })
    renderGenerate(
      generationClient({
        ai: { knowledgeExtractions: { create } },
      }),
      '/generate?mode=extraction&document_id=document-1',
    )
    const form = await findForm('知识点提取表单')
    await userEvent.type(within(form).getByLabelText('起始页'), '5')
    await userEvent.type(within(form).getByLabelText('结束页'), '2')
    await userEvent.click(
      within(form).getByRole('button', { name: '开始提取' }),
    )
    expect(
      await within(form).findByText('起始页不能大于结束页'),
    ).toBeInTheDocument()
    expect(create).not.toHaveBeenCalled()
  })

  it('shows server errors from generation creation', async () => {
    const create = vi
      .fn()
      .mockRejectedValue(
        new AqbClientError('该 AI 用途尚未绑定模型', {
          code: 40905,
          status: 409,
        }),
      )
    renderGenerate(
      generationClient({ ai: { generations: { create } } }),
      '/generate?document_id=document-1',
    )
    const form = await findForm('题目生成表单')
    await userEvent.click(
      within(form).getByRole('button', { name: '开始生成' }),
    )
    expect(
      await within(form).findByText('该 AI 用途尚未绑定模型'),
    ).toBeInTheDocument()
  })
})

describe('GenerationsPage', () => {
  it('renders status, result summary and latest job progress', async () => {
    const generation = mockGeneration({
      id: 'generation-1',
      task_type: 'question_generation',
      status: 'partial',
      bank_id: 'bank-1',
      document_id: 'document-1',
      job_id: 'job-1',
      result: {
        requested: 10,
        generated: 5,
        skipped: [],
        auto_extracted: false,
        truncated_source: false,
        counts: {
          total: 5,
          pending_review: 4,
          approved: 1,
          rejected: 0,
        },
      },
    })
    const jobsGet = vi.fn(async (_id: string) => {
      void _id
      return mockJob({ id: 'job-1', status: 'running', progress: 50 })
    })
    renderList(
      generationClient({
        ai: {
          generations: {
            list: vi.fn(async () => ({
              items: [generation],
              total: 1,
              page: 1,
              page_size: 20,
            })),
          },
        },
        jobs: { get: jobsGet },
      }),
    )

    expect(
      await screen.findByRole('heading', { level: 1, name: '生成记录' }),
    ).toBeInTheDocument()
    expect(await screen.findByText('部分完成')).toBeInTheDocument()
    expect(
      screen.getByText('生成 5 · 待审 4 · 通过 1 · 驳回 0'),
    ).toBeInTheDocument()
    expect(await screen.findByText('运行中 · 50%')).toBeInTheDocument()
    expect(
      screen.getByRole('progressbar', {
        name: '生成 generation-1 任务进度',
      }),
    ).toHaveAttribute('aria-valuenow', '50')
    expect(
      screen.getByRole('link', { name: '查看生成 generation-1' }),
    ).toHaveAttribute('href', '/generations/generation-1')
  })

  it('filters and paginates generations on the server', async () => {
    const generation = mockGeneration({ id: 'generation-1' })
    const list = vi.fn(async () => ({
      items: [generation],
      total: 45,
      page: 1,
      page_size: 20,
    }))
    renderList(
      generationClient({
        ai: { generations: { list } },
      }),
    )
    await screen.findByText('第 1 / 3 页')
    expect(list).toHaveBeenCalledWith({
      page: 1,
      page_size: 20,
    })

    await userEvent.click(screen.getByRole('button', { name: '下一页' }))
    await waitFor(() =>
      expect(lastGenerationFilter(list)).toEqual({
        page: 2,
        page_size: 20,
      }),
    )

    await userEvent.selectOptions(
      screen.getByLabelText('任务类型'),
      'question_generation',
    )
    await waitFor(() =>
      expect(lastGenerationFilter(list)).toMatchObject({
        task_type: 'question_generation',
        page: 1,
      }),
    )

    await userEvent.selectOptions(screen.getByLabelText('状态'), 'failed')
    await waitFor(() =>
      expect(lastGenerationFilter(list)).toMatchObject({
        status: 'failed',
        page: 1,
      }),
    )
    await userEvent.selectOptions(
      screen.getByLabelText('题库'),
      'bank-1',
    )
    await waitFor(() =>
      expect(lastGenerationFilter(list)).toMatchObject({
        bank_id: 'bank-1',
        page: 1,
      }),
    )
    await screen.findByRole('option', { name: 'Source Document' })
    await userEvent.selectOptions(
      screen.getByLabelText('资料'),
      'document-1',
    )
    await waitFor(() =>
      expect(lastGenerationFilter(list)).toMatchObject({
        document_id: 'document-1',
        page: 1,
      }),
    )
  })

  it('shows the empty state and retries a failed list request', async () => {
    const empty = renderList(generationClient())
    expect(await screen.findByText('暂无生成记录')).toBeInTheDocument()
    empty.unmount()

    const list = vi.fn().mockRejectedValue(new Error('生成列表不可用'))
    renderList(
      generationClient({ ai: { generations: { list } } }),
    )
    expect(await screen.findByText('生成列表不可用')).toBeInTheDocument()
    const calls = list.mock.calls.length
    await userEvent.click(screen.getByRole('button', { name: '重试' }))
    await waitFor(() => expect(list.mock.calls.length).toBe(calls + 1))
  })
})

describe('GenerationDetailPage', () => {
  const baseDetail = {
    id: 'generation-1',
    task_type: 'question_generation' as const,
    status: 'partial' as const,
    bank_id: 'bank-1',
    document_id: 'document-1',
    params: { count: 2, difficulty: 'medium' },
    result: {
      requested: 2,
      generated: 1,
      skipped: [{ index: 1, reason: '重复题干' }],
      auto_extracted: false,
      truncated_source: false,
      counts: {
        total: 1,
        pending_review: 1,
        approved: 0,
        rejected: 0,
      },
    },
    result_count: 1,
    items: [mockItem()],
    counts: {
      total: 1,
      pending_review: 1,
      approved: 0,
      rejected: 0,
    },
  }

  it('shows result, skipped items, params, items, job progress and logs', async () => {
    const logs = vi.fn(async () => ({
      items: [
        mockJobLog({ id: 'log-1', message: '开始生成题目' }),
      ],
      total: 1,
      page: 1,
      page_size: 20,
    }))
    const detail = makeDetail(baseDetail, mockJob({
      id: 'job-1',
      status: 'running',
      progress: 50,
    }))
    renderDetail(
      generationClient({
        ai: { generations: { get: vi.fn(async () => detail) } },
        jobs: { logs },
      }),
    )

    expect(
      await screen.findByRole('heading', { level: 1, name: '生成详情' }),
    ).toBeInTheDocument()
    expect(await screen.findByText('部分完成')).toBeInTheDocument()
    expect(screen.getByText('请求 2')).toBeInTheDocument()
    expect(screen.getByText('生成 1')).toBeInTheDocument()
    expect(screen.getByText('跳过 1')).toBeInTheDocument()
    expect(screen.getByText('第 2 项：重复题干')).toBeInTheDocument()
    expect(screen.getByText('Generated One')).toBeInTheDocument()
    expect(screen.getByText('单选题 · 中等')).toBeInTheDocument()
    expect(screen.getByText(/进度 50%/)).toBeInTheDocument()
    expect(await screen.findByText('开始生成题目')).toBeInTheDocument()
    expect(logs).toHaveBeenCalledWith('job-1', 1, 20)
    expect(document.body.textContent).toContain('"count": 2')
  })

  it('confirms selected generation items with question_ids', async () => {
    const confirm = vi.fn(
      async (_id: string, _request: GenerationReviewRequest) => {
        void _id
        void _request
        return mockGenerationReviewResult({
          approved: 1,
          counts: {
            total: 2,
            pending_review: 1,
            approved: 1,
            rejected: 0,
          },
        })
      },
    )
    const get = vi.fn(async () =>
      makeDetail({
        ...baseDetail,
        items: [
          mockItem(),
          mockItem({
            id: 'item-2',
            item_index: 1,
            question_id: 'q-2',
            question_snapshot: {
              type: 'true_false',
              stem: 'Generated Two',
              difficulty: 'hard',
            },
          }),
        ],
        counts: {
          total: 2,
          pending_review: 2,
          approved: 0,
          rejected: 0,
        },
      }),
    )
    renderDetail(
      generationClient({
        ai: {
          generations: {
            get,
            confirm,
          },
        },
      }),
    )
    const checkbox = await screen.findByRole('checkbox', {
      name: '选择生成题目 Generated One',
    })
    await userEvent.click(checkbox)
    await userEvent.click(
      screen.getByRole('button', { name: '确认选中（1）' }),
    )
    await waitFor(() =>
      expect(confirm).toHaveBeenCalledWith('generation-1', {
        question_ids: ['q-1'],
      }),
    )
    expect(
      await screen.findByText('本次通过 1 · 本次驳回 0'),
    ).toBeInTheDocument()
    expect(
      screen.getByText(
        '当前总计 2 · 待审核 1 · 已通过 1 · 已驳回 0',
      ),
    ).toBeInTheDocument()
    await waitFor(() => expect(get.mock.calls.length).toBeGreaterThan(1))
  })

  it('confirms all pending generation items', async () => {
    const confirm = vi.fn(
      async (_id: string, _request: GenerationReviewRequest) => {
        void _id
        void _request
        return mockGenerationReviewResult()
      },
    )
    renderDetail(
      generationClient({
        ai: {
          generations: {
            get: vi.fn(async () => makeDetail(baseDetail)),
            confirm,
          },
        },
      }),
    )
    await screen.findByText('Generated One')
    await userEvent.click(
      screen.getByRole('button', { name: '全部确认' }),
    )
    await waitFor(() =>
      expect(confirm).toHaveBeenCalledWith('generation-1', {
        all: true,
      }),
    )
  })

  it('requires a reject reason and sends selected ids with skipped results', async () => {
    const reject = vi.fn(
      async (_id: string, _request: GenerationReviewRequest) => {
        void _id
        void _request
        return mockGenerationReviewResult({
          rejected: 1,
          skipped: [{ question_id: 'q-2', reason: '题目已审核' }],
          counts: {
            total: 2,
            pending_review: 1,
            approved: 0,
            rejected: 1,
          },
        })
      },
    )
    renderDetail(
      generationClient({
        ai: {
          generations: {
            get: vi.fn(async () =>
              makeDetail({
                ...baseDetail,
                items: [
                  mockItem(),
                  mockItem({
                    id: 'item-2',
                    item_index: 1,
                    question_id: 'q-2',
                    question_snapshot: {
                      type: 'true_false',
                      stem: 'Generated Two',
                      difficulty: 'hard',
                    },
                  }),
                ],
              }),
            ),
            reject,
          },
        },
      }),
    )
    await screen.findByText('Generated One')
    await userEvent.click(
      screen.getByRole('checkbox', {
        name: '选择生成题目 Generated One',
      }),
    )
    await userEvent.click(
      screen.getByRole('button', { name: '驳回选中' }),
    )
    const dialog = await screen.findByRole('dialog')
    await userEvent.click(
      within(dialog).getByRole('button', { name: '驳回' }),
    )
    expect(
      await within(dialog).findByText('驳回原因不能为空'),
    ).toBeInTheDocument()
    expect(reject).not.toHaveBeenCalled()

    await userEvent.type(
      within(dialog).getByLabelText('驳回原因'),
      '题意不完整',
    )
    await userEvent.click(
      within(dialog).getByRole('button', { name: '驳回' }),
    )
    await waitFor(() =>
      expect(reject).toHaveBeenCalledWith('generation-1', {
        reason: '题意不完整',
        question_ids: ['q-1'],
      }),
    )
    expect(await screen.findByText('跳过 1 项')).toBeInTheDocument()
    expect(screen.getByText('q-2：题目已审核')).toBeInTheDocument()
    expect(
      screen.getByText('本次通过 0 · 本次驳回 1'),
    ).toBeInTheDocument()
  })

  it('renders knowledge extraction created, existing, points and errors', async () => {
    const detail = makeDetail(
      {
        ...baseDetail,
        task_type: 'knowledge_extraction',
        status: 'partial',
        result: {
          chunks_total: 2,
          chunks_succeeded: 2,
          chunks_failed: 1,
          errors: [
            { chunk_index: 1, message: '响应缺少 knowledge_points 数组' },
          ],
          created: 1,
          existing: 1,
          points: [
            { id: 'kp-1', name: 'Point A', created: true },
            { id: 'kp-2', name: 'Point B', created: false },
          ],
        },
        result_count: 2,
        items: [],
        counts: {
          total: 0,
          pending_review: 0,
          approved: 0,
          rejected: 0,
        },
      },
      mockJob({ status: 'succeeded', progress: 100 }),
    )
    renderDetail(
      generationClient({
        ai: { generations: { get: vi.fn(async () => detail) } },
      }),
    )
    expect(
      await screen.findByText('分块 2 / 2 成功'),
    ).toBeInTheDocument()
    expect(screen.getByText('失败 1')).toBeInTheDocument()
    expect(screen.getByText('新增知识点 1')).toBeInTheDocument()
    expect(screen.getByText('已存在 1')).toBeInTheDocument()
    expect(screen.getByText('Point A（新增）')).toBeInTheDocument()
    expect(screen.getByText('Point B（已存在）')).toBeInTheDocument()
    expect(
      screen.getByText('响应缺少 knowledge_points 数组'),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole('region', { name: '生成题目审核' }),
    ).not.toBeInTheDocument()
  })

  it('shows the error state when the generation is missing', async () => {
    renderDetail(
      generationClient({
        ai: {
          generations: {
            get: vi
              .fn()
              .mockRejectedValue(
                new AqbClientError('生成记录不存在', {
                  code: 40401,
                  status: 404,
                }),
              ),
          },
        },
      }),
    )
    expect(
      await screen.findByText('生成记录不存在'),
    ).toBeInTheDocument()
  })

  it('polls an active generation and stops after a terminal state', async () => {
    const running = makeDetail(
      {
        ...baseDetail,
        status: 'running',
        items: [],
        counts: {
          total: 0,
          pending_review: 0,
          approved: 0,
          rejected: 0,
        },
      },
      mockJob({ status: 'running', progress: 50 }),
    )
    const succeeded = makeDetail(
      {
        ...baseDetail,
        status: 'succeeded',
        items: [],
        counts: {
          total: 0,
          pending_review: 0,
          approved: 0,
          rejected: 0,
        },
      },
      mockJob({ status: 'succeeded', progress: 100 }),
    )
    const get = vi
      .fn()
      .mockResolvedValueOnce(running)
      .mockResolvedValueOnce(succeeded)
    const logs = vi.fn(async () => ({
      items: [],
      total: 0,
      page: 1,
      page_size: 20,
    }))
    renderDetail(
      generationClient({
        ai: { generations: { get } },
        jobs: { logs },
      }),
    )
    expect(await screen.findByText(/进度 50%/)).toBeInTheDocument()
    expect(
      await screen.findByText(/进度 100%/, {}, { timeout: 5_000 }),
    ).toBeInTheDocument()
    expect(get).toHaveBeenCalledTimes(2)
    await new Promise((resolve) => setTimeout(resolve, 2_300))
    expect(get).toHaveBeenCalledTimes(2)
  }, 10_000)
})
