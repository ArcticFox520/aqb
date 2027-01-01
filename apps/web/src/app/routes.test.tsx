import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'
import App from '@/app/App'
import { NavList } from '@/components/layout/nav-list'
import {
  findNavLabel,
  NAV_GROUPS,
  READY_NAV_ITEMS,
} from '@/components/layout/nav-config'
import {
  mockAiBindings,
  mockDocument,
  mockDocumentCapabilities,
  mockDocumentPage,
  mockDocumentPageDetail,
  mockGeneration,
  mockGenerationDetail,
  mockJob,
} from '@/test/mock-client'

function jsonResponse(body: unknown): Response {
  return new Response(JSON.stringify(body), {
    status: 200,
    headers: { 'Content-Type': 'application/json' },
  })
}

function stubFetch() {
  const document = mockDocument({
    id: 'document-1',
    title: '资料路由',
    latest_job_id: 'job-1',
  })
  const generation = mockGeneration({
    id: 'generation-1',
    task_type: 'question_generation',
    status: 'succeeded',
    bank_id: 'bank-1',
    job_id: 'job-1',
  })
  const question = {
    id: 'question-1',
    bank_id: 'bank-1',
    category_id: null,
    type: 'true_false',
    stem: 'Route Question',
    options: [],
    answer_json: true,
    reference_answer: null,
    explanation: null,
    difficulty: 'medium',
    default_score: 1,
    scoring_rubric: [],
    review_status: 'approved',
    status: 'active',
    created_via: 'manual',
    ai_generated: false,
    ai_generation_job_id: null,
    source: {
      document_id: null,
      page_numbers: [],
      snapshot: null,
      excerpt: null,
    },
    knowledge_points: [],
    tags: [],
    current_version_no: 1,
    revision: 1,
    reviewed_at: null,
    rejected_reason: null,
    created_at: 0,
    updated_at: 0,
    deleted_at: null,
  }
  vi.stubGlobal(
    'fetch',
    vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input)
      const path = new URL(url, 'http://localhost').pathname
      let data: unknown = {}
      if (path === '/api/v1/health') {
        data = { status: 'ok', version: '0.1.0' }
      } else if (path === '/api/v1/info') {
        data = { name: 'AQB Next', version: '0.1.0' }
      } else if (path === '/api/v1/questions') {
        data = { items: [], total: 0, page: 1, page_size: 20 }
      } else if (path === '/api/v1/questions/question-1') {
        data = question
      } else if (path === '/api/v1/documents') {
        data = { items: [document], total: 1, page: 1, page_size: 20 }
      } else if (path === '/api/v1/documents/capabilities') {
        data = mockDocumentCapabilities()
      } else if (path === '/api/v1/documents/document-1') {
        data = document
      } else if (path === '/api/v1/documents/document-1/pages') {
        data = {
          items: [mockDocumentPage({ page_no: 1 })],
          total: 1,
          page: 1,
          page_size: 20,
        }
      } else if (path === '/api/v1/documents/document-1/pages/1') {
        data = mockDocumentPageDetail()
      } else if (path === '/api/v1/jobs/job-1') {
        data = mockJob()
      } else if (path === '/api/v1/jobs/job-1/logs') {
        data = { items: [], total: 0, page: 1, page_size: 20 }
      } else if (path === '/api/v1/jobs') {
        data = { items: [], total: 0, page: 1, page_size: 20 }
      } else if (path === '/api/v1/ai/generations') {
        data = {
          items: [generation],
          total: 1,
          page: 1,
          page_size: 20,
        }
      } else if (path === '/api/v1/ai/generations/generation-1') {
        data = {
          ...mockGenerationDetail({
            ...generation,
            items: [],
            counts: {
              total: 0,
              pending_review: 0,
              approved: 0,
              rejected: 0,
            },
          }),
          job: mockJob({ id: 'job-1' }),
        }
      } else if (path === '/api/v1/ai/providers') {
        data = []
      } else if (path === '/api/v1/ai/models') {
        data = []
      } else if (path === '/api/v1/ai/bindings') {
        data = mockAiBindings()
      } else if (path === '/api/v1/ai/usage') {
        data = { items: [], total: 0, page: 1, page_size: 20 }
      } else if (path.endsWith('/versions')) {
        data = { items: [], total: 0 }
      } else if (
        path === '/api/v1/question-banks' ||
        path === '/api/v1/categories' ||
        path === '/api/v1/knowledge-points' ||
        path === '/api/v1/tags'
      ) {
        data = { items: [], total: 0 }
      }
      return jsonResponse({
        code: 0,
        message: 'success',
        data,
        request_id: 'request-routes',
      })
    }),
  )
}

afterEach(() => {
  vi.unstubAllGlobals()
  window.history.replaceState({}, '', '/')
})

describe('Phase 3 routes', () => {
  it('renders real routes for every ready navigation target and question sub-route', async () => {
    stubFetch()
    const routes: Array<[string, string]> = [
      ['/', '资料与 AI'],
      ['/settings', '设置'],
      ['/banks', '题库'],
      ['/questions', '题目'],
      ['/questions/new', '新建题目'],
      ['/questions/question-1', '题目详情'],
      ['/questions/question-1/edit', '编辑题目'],
      ['/categories', '分类'],
      ['/knowledge-points', '知识点'],
    ]

    for (const [path, heading] of routes) {
      window.history.pushState({}, '', path)
      const queryClient = new QueryClient({
        defaultOptions: { queries: { retry: false } },
      })
      const view = render(
        <QueryClientProvider client={queryClient}>
          <App />
        </QueryClientProvider>,
      )

      expect(
        await screen.findByRole('heading', { level: 1, name: heading }),
        path,
      ).toBeInTheDocument()
      expect(screen.queryByText('页面不存在')).not.toBeInTheDocument()

      view.unmount()
      queryClient.clear()
    }
  })
})

describe('Phase 3 navigation', () => {
  it('marks content modules ready and links every ready item', () => {
    const readyIds = READY_NAV_ITEMS.map((item) => item.id)
    expect(readyIds).toEqual(
      expect.arrayContaining([
        'question-banks',
        'questions',
        'categories',
        'knowledge-points',
      ]),
    )
    expect(
      READY_NAV_ITEMS.map((item) => item.to),
    ).toEqual(
      expect.arrayContaining([
        '/banks',
        '/questions',
        '/categories',
        '/knowledge-points',
      ]),
    )
    for (const item of READY_NAV_ITEMS) {
      expect(item.to, item.label).toBeTruthy()
    }

    render(
      <MemoryRouter>
        <NavList />
      </MemoryRouter>,
    )
    for (const item of READY_NAV_ITEMS) {
      const link = screen.getByRole('link', { name: item.label })
      expect(link).toHaveAttribute('href', item.to)
    }
    const planned = NAV_GROUPS.flatMap((group) => group.items).filter(
      (item) => item.status === 'planned',
    )
    for (const item of planned) {
      expect(item.to, item.label).toBeUndefined()
      expect(
        screen.queryByRole('link', { name: item.label }),
      ).not.toBeInTheDocument()
      const label = screen.getByText(item.label)
      expect(label.closest('[aria-disabled="true"]')).not.toBeNull()
    }
  })

  it('uses the longest matching prefix for the shell title', () => {
    expect(findNavLabel('/')).toBe('总览')
    expect(findNavLabel('/settings')).toBe('设置')
    expect(findNavLabel('/banks')).toBe('题库')
    expect(findNavLabel('/banks/bank-1')).toBe('题库')
    expect(findNavLabel('/questions')).toBe('题目')
    expect(findNavLabel('/questions/question-1/edit')).toBe('题目')
    expect(findNavLabel('/categories')).toBe('分类')
    expect(findNavLabel('/knowledge-points')).toBe('知识点')
    expect(findNavLabel('/not-a-route')).toBe('页面')
  })
})

describe('Phase 4 routes', () => {
  it('renders document list and detail routes', async () => {
    stubFetch()
    const routes: Array<[string, string]> = [
      ['/documents', '资料'],
      ['/documents/document-1', '资料详情'],
      ['/ai/providers', 'AI 服务商'],
      ['/generate', 'AI 生成'],
      ['/generations', '生成记录'],
      ['/generations/generation-1', '生成详情'],
      ['/jobs', '任务'],
    ]

    for (const [path, heading] of routes) {
      window.history.pushState({}, '', path)
      const queryClient = new QueryClient({
        defaultOptions: { queries: { retry: false } },
      })
      const view = render(
        <QueryClientProvider client={queryClient}>
          <App />
        </QueryClientProvider>,
      )

      expect(
        await screen.findByRole('heading', { level: 1, name: heading }),
        path,
      ).toBeInTheDocument()
      expect(screen.queryByText('页面不存在')).not.toBeInTheDocument()

      view.unmount()
      queryClient.clear()
    }
  })

  it('marks document, AI provider and generation routes ready', () => {
    expect(READY_NAV_ITEMS.map((item) => item.id)).toContain('documents')
    expect(
      READY_NAV_ITEMS.find((item) => item.id === 'documents')?.to,
    ).toBe('/documents')
    expect(findNavLabel('/documents')).toBe('资料')
    expect(findNavLabel('/documents/document-1')).toBe('资料')
    expect(READY_NAV_ITEMS.map((item) => item.id)).toContain('ai-providers')
    expect(
      READY_NAV_ITEMS.find((item) => item.id === 'ai-providers')?.to,
    ).toBe('/ai/providers')
    expect(findNavLabel('/ai/providers')).toBe('AI 服务商')
    expect(READY_NAV_ITEMS.map((item) => item.id)).toContain(
      'ai-generation',
    )
    expect(
      READY_NAV_ITEMS.find((item) => item.id === 'ai-generation')?.to,
    ).toBe('/generations')
    expect(findNavLabel('/generations')).toBe('AI 生成')
    expect(findNavLabel('/generations/generation-1')).toBe('AI 生成')
    expect(findNavLabel('/generate')).toBe('AI 生成')
    expect(READY_NAV_ITEMS.map((item) => item.id)).toContain('jobs')
    expect(
      READY_NAV_ITEMS.find((item) => item.id === 'jobs')?.to,
    ).toBe('/jobs')
    expect(findNavLabel('/jobs')).toBe('任务')

    const items = NAV_GROUPS.flatMap((group) => group.items)
    for (const id of ['backups']) {
      const item = items.find((candidate) => candidate.id === id)
      expect(item?.status, id).toBe('planned')
      expect(item?.to, id).toBeUndefined()
    }
  })
})
