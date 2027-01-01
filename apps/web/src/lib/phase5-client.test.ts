import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { HttpAqbClient } from './http-client'
import { learningKeys } from '@/features/learning/query-keys'

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json' },
  })
}

function envelope(data: unknown) {
  return { code: 0, message: 'success', data, request_id: 'r1' }
}

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('HttpAqbClient phase 5 mapping', () => {
  it('sends practice create with the idempotency header', async () => {
    const fetchMock = vi.fn().mockResolvedValue(jsonResponse(envelope({ session: {}, created: true })))
    vi.stubGlobal('fetch', fetchMock)
    await new HttpAqbClient('http://test/api/v1').practice.create(
      { mode: 'custom', question_ids: ['q1'], count: 1 },
      'key-1',
    )
    expect(fetchMock).toHaveBeenCalledWith(
      'http://test/api/v1/practice/sessions',
      expect.objectContaining({
        method: 'POST',
        headers: expect.objectContaining({ 'Idempotency-Key': 'key-1' }),
      }),
    )
  })

  it('maps grading list query and settings update', async () => {
    const fetchMock = vi.fn().mockResolvedValue(
      jsonResponse(envelope({ items: [], total: 0, page: 1, page_size: 20 })),
    )
    vi.stubGlobal('fetch', fetchMock)
    const client = new HttpAqbClient('http://test/api/v1')
    await client.grading.list({ status: 'pending_confirmation', page: 2 })
    expect(fetchMock).toHaveBeenCalledWith(
      'http://test/api/v1/grading?status=pending_confirmation&page=2',
      expect.any(Object),
    )
    fetchMock.mockResolvedValue(jsonResponse(envelope({ settings: {} })))
    await client.settings.update({
      review_include_exams: false,
      exam_auto_submit_on_timeout: true,
      stats_timezone: 'UTC',
      stats_subjective_correct_ratio: 0.6,
    })
    expect(fetchMock).toHaveBeenLastCalledWith(
      'http://test/api/v1/settings/learning',
      expect.objectContaining({ method: 'PUT' }),
    )
  })
})

describe('learning query keys', () => {
  it('keeps keys stable and namespaced', () => {
    expect(learningKeys.practice.detail('s1')).toEqual(['learning', 'practice', 'detail', 's1'])
    expect(learningKeys.grading.list({ page: 1 })).toEqual([
      'learning',
      'grading',
      'list',
      { page: 1 },
    ])
    expect(learningKeys.settings.detail).toEqual(['learning', 'settings', 'learning'])
  })
})

describe('mock client phase 5 defaults and overrides', () => {
  beforeEach(() => {
    vi.resetModules()
  })

  it('provides default namespaces and allows overrides', async () => {
    const { makeMockClient } = await import('@/test/mock-client')
    const client = makeMockClient()
    const page = await client.grading.list()
    expect(page.total).toBe(0)
    const capabilities = await client.practice.recognitionCapabilities()
    expect(capabilities.ocr_available).toBe(false)
    const settings = await client.settings.get()
    expect(settings.settings.stats_timezone).toBe('Asia/Shanghai')
    const overridden = makeMockClient({
      grading: { list: vi.fn(async () => ({ items: [], total: 3, page: 1, page_size: 20 })) },
    })
    expect((await overridden.grading.list()).total).toBe(3)
  })
})
