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

function jsonResponse(body: unknown): Response {
  return new Response(JSON.stringify(body), {
    status: 200,
    headers: { 'Content-Type': 'application/json' },
  })
}

function stubFetch() {
  vi.stubGlobal(
    'fetch',
    vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input)
      const data = url.endsWith('/health')
        ? { status: 'ok', version: '0.1.0' }
        : url.endsWith('/info')
          ? { name: 'AQB Next', version: '0.1.0' }
          : {}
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
      ['/', '题库核心'],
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
