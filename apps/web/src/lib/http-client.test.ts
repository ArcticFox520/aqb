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
