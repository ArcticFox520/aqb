import { afterEach, describe, expect, it, vi } from 'vitest'
import { HttpAqbClient } from './http-client'

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json' },
  })
}

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('HttpAqbClient', () => {
  it('unwraps a successful API envelope', async () => {
    const fetchMock = vi.fn().mockResolvedValue(
      jsonResponse({
        code: 0,
        message: 'success',
        data: { status: 'ok', version: '0.1.0' },
        request_id: 'request-1',
      }),
    )
    vi.stubGlobal('fetch', fetchMock)

    const health = await new HttpAqbClient('http://test/api/v1').getHealth()

    expect(health).toEqual({ status: 'ok', version: '0.1.0' })
    expect(fetchMock).toHaveBeenCalledWith(
      'http://test/api/v1/health',
      expect.objectContaining({ credentials: 'same-origin' }),
    )
  })

  it('throws an error carrying the business code and request id', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn().mockResolvedValue(
        jsonResponse(
          {
            code: 40401,
            message: 'resource not found',
            data: null,
            request_id: 'request-404',
          },
          404,
        ),
      ),
    )

    await expect(new HttpAqbClient('http://test/api/v1').getInfo()).rejects.toMatchObject({
      name: 'AqbClientError',
      code: 40401,
      requestId: 'request-404',
      status: 404,
    })
  })

  it('falls back to the response header for the request id', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn().mockResolvedValue(
        new Response('not json', {
          status: 500,
          headers: { 'X-Request-ID': 'header-request-id' },
        }),
      ),
    )

    await expect(new HttpAqbClient('http://test/api/v1').getHealth()).rejects.toMatchObject({
      requestId: 'header-request-id',
      status: 500,
    })
  })
})

describe('HttpAqbClient resource requests', () => {
  function envelope(data: unknown) {
    return {
      code: 0,
      message: 'success',
      data,
      request_id: 'request-success',
    }
  }

  it('sends JSON bodies with the right method and headers', async () => {
    const fetchMock = vi
      .fn()
      .mockImplementation(async () => jsonResponse(envelope({ id: 'bank-1' })))
    vi.stubGlobal('fetch', fetchMock)
    const client = new HttpAqbClient('http://test/api/v1')

    await client.questionBanks.create({ name: 'Bank' })

    expect(fetchMock).toHaveBeenCalledWith(
      'http://test/api/v1/question-banks',
      expect.objectContaining({
        method: 'POST',
        credentials: 'same-origin',
        headers: expect.objectContaining({
          Accept: 'application/json',
          'Content-Type': 'application/json',
        }),
        body: JSON.stringify({ name: 'Bank' }),
      }),
    )
  })

  it('serializes query parameters and skips absent values', async () => {
    const fetchMock = vi
      .fn()
      .mockImplementation(async () =>
        jsonResponse(envelope({ items: [], total: 0, page: 2, page_size: 10 })),
      )
    vi.stubGlobal('fetch', fetchMock)
    const client = new HttpAqbClient('http://test/api/v1')

    await client.questions.list({
      bank_id: 'bank-1',
      type: 'single_choice',
      include_subcategories: false,
      page: 2,
      page_size: 10,
    })

    const [calledUrl, init] = fetchMock.mock.calls[0] as [string, RequestInit]
    const url = new URL(calledUrl)
    expect(url.pathname).toBe('/api/v1/questions')
    expect(url.searchParams.get('bank_id')).toBe('bank-1')
    expect(url.searchParams.get('type')).toBe('single_choice')
    expect(url.searchParams.get('include_subcategories')).toBe('false')
    expect(url.searchParams.get('page')).toBe('2')
    expect(url.searchParams.get('page_size')).toBe('10')
    expect(url.searchParams.has('difficulty')).toBe(false)
    expect(init.method).toBe('GET')
    expect(init.body).toBeUndefined()
  })

  it('sends delete revisions in the query string and encodes ids', async () => {
    const fetchMock = vi
      .fn()
      .mockImplementation(async () =>
        jsonResponse(envelope({ deleted: true })),
      )
    vi.stubGlobal('fetch', fetchMock)
    const client = new HttpAqbClient('http://test/api/v1')

    await client.questionBanks.delete('bank 1', 7)

    const [calledUrl, init] = fetchMock.mock.calls[0] as [string, RequestInit]
    const url = new URL(calledUrl)
    expect(url.pathname).toBe('/api/v1/question-banks/bank%201')
    expect(url.searchParams.get('expected_revision')).toBe('7')
    expect(init.method).toBe('DELETE')
  })

  it('maps 422 validation errors with code, status and request id', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn().mockResolvedValue(
        jsonResponse(
          {
            code: 42200,
            message: '题库名称不能为空',
            data: null,
            request_id: 'request-422',
          },
          422,
        ),
      ),
    )

    await expect(
      new HttpAqbClient('http://test/api/v1').questionBanks.create({
        name: '   ',
      }),
    ).rejects.toMatchObject({
      name: 'AqbClientError',
      message: '题库名称不能为空',
      code: 42200,
      status: 422,
      requestId: 'request-422',
    })
  })
})
