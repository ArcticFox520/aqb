import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import App from '@/app/App'
import { NAV_GROUPS, READY_NAV_ITEMS } from '@/components/layout/nav-config'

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
      const path = new URL(String(input), 'http://localhost').pathname
      let data: unknown = { items: [], total: 0, page: 1, page_size: 20 }
      if (path === '/api/v1/health') data = { status: 'ok', version: '1.0.0' }
      else if (path === '/api/v1/info') data = { name: 'AQB Next', version: '1.0.0' }
      else if (path === '/api/v1/settings/learning')
        data = {
          settings: {
            review_include_exams: false,
            exam_auto_submit_on_timeout: true,
            stats_timezone: 'Asia/Shanghai',
            stats_subjective_correct_ratio: 0.6,
          },
          sm2_policy: {
            initial_interval_days: 1,
            ease_default: 2.5,
            min_ease: 1.3,
            mastered_interval_days: 21,
          },
          stats_state: {
            timezone: 'Asia/Shanghai',
            subjective_correct_ratio: 0.6,
            caliber_version: 1,
            rebuilt_at: 0,
          },
        }
      else if (path === '/api/v1/reviews/summary')
        data = {
          due_now: 0,
          due_today: 0,
          overdue: 0,
          next_due_at: null,
          active_count: 0,
          paused_count: 0,
          mastered_count: 0,
          policy: {
            initial_interval_days: 1,
            ease_default: 2.5,
            min_ease: 1.3,
            mastered_interval_days: 21,
          },
          include_exams: false,
          timezone: 'Asia/Shanghai',
        }
      else if (path === '/api/v1/statistics/overview')
        data = {
          from_date: null,
          to_date: null,
          answer_count: 0,
          correct_count: 0,
          wrong_count: 0,
          accuracy: 0,
          attempt_count: 0,
          confirmed_score_sum: 0,
          max_score_sum: 0,
          score_rate: 0,
          practice_session_count: 0,
          review_session_count: 0,
          exam_count: 0,
          review_count: 0,
          study_duration_ms: 0,
          by_type: [],
        }
      else if (path === '/api/v1/statistics/trends')
        data = { granularity: 'day', from_date: '2026-01-01', to_date: '2026-01-01', points: [] }
      else if (path === '/api/v1/statistics/knowledge-points') data = { items: [] }
      else if (path === '/api/v1/statistics/mistakes')
        data = { total: 0, unmastered: 0, mastered: 0, by_type: [], by_bank: [] }
      else if (path === '/api/v1/documents/capabilities')
        data = {
          poppler: { available: false, version: null, message: null },
          tesseract: { available: false, version: null, message: null },
          ocr_languages: [],
          limits: {
            max_file_bytes: 0,
            max_image_bytes: 0,
            max_request_bytes: 0,
            max_pages: 0,
            max_page_text_chars: 0,
            chunk_max_chars: 0,
            text_threshold_chars: 0,
            max_image_side: 0,
            max_image_pixels: 0,
            pdf_dpi: 0,
            command_timeout_seconds: 0,
            default_ocr_languages: '',
          },
        }
      return jsonResponse({ code: 0, message: 'success', data, request_id: 'r1' })
    }),
  )
}

afterEach(() => {
  vi.unstubAllGlobals()
  window.history.replaceState({}, '', '/')
})

describe('Phase 5 routes and navigation', () => {
  it('renders every learning route and marks it ready', async () => {
    expect(READY_NAV_ITEMS.map((item) => item.id)).toEqual(
      expect.arrayContaining([
        'practice',
        'grading',
        'mistakes',
        'favorites',
        'reviews',
        'exams',
        'statistics',
      ]),
    )
    for (const item of NAV_GROUPS.flatMap((group) => group.items).filter((item) =>
      ['practice', 'grading', 'mistakes', 'favorites', 'reviews', 'exams', 'statistics'].includes(
        item.id,
      ),
    )) {
      expect(item.status).toBe('ready')
      expect(item.to).toBeTruthy()
    }
    stubFetch()
    const routes: Array<[string, string]> = [
      ['/practice', '练习'],
      ['/grading', '阅卷'],
      ['/mistakes', '错题'],
      ['/favorites', '收藏'],
      ['/reviews', '复习'],
      ['/exams', '考试'],
      ['/statistics', '统计'],
      ['/settings', '设置'],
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
      expect(await screen.findByRole('heading', { level: 1, name: heading }), path).toBeInTheDocument()
      expect(screen.queryByText('页面不存在')).not.toBeInTheDocument()
      view.unmount()
      queryClient.clear()
    }
  })
})
