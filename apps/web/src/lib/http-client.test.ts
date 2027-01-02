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

describe('HttpAqbClient LAN token', () => {
  it('adds a stored bearer token to JSON and streaming requests', async () => {
    const { setAuthToken } = await import('./auth-token')
    const fetchMock = vi
      .fn()
      .mockImplementation(async () =>
        jsonResponse({
          code: 0,
          message: 'success',
          data: { status: 'ok', version: '0.1.0' },
          request_id: 'request-1',
        }),
      )
    vi.stubGlobal('fetch', fetchMock)
    const client = new HttpAqbClient('http://test/api/v1')
    try {
      setAuthToken('lan-token-value')
      await client.getHealth()
      expect(fetchMock).toHaveBeenCalledWith(
        'http://test/api/v1/health',
        expect.objectContaining({
          headers: expect.objectContaining({
            Authorization: 'Bearer lan-token-value',
          }),
        }),
      )
    } finally {
      setAuthToken(null)
    }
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

describe('HttpAqbClient phase 4 resources', () => {
  function envelope(data: unknown) {
    return {
      code: 0,
      message: 'success',
      data,
      request_id: 'request-success',
    }
  }

  function stubFetch(data: unknown = {}) {
    const fetchMock = vi
      .fn()
      .mockImplementation(async () => jsonResponse(envelope(data)))
    vi.stubGlobal('fetch', fetchMock)
    return fetchMock
  }

  function expectRequest(
    fetchMock: ReturnType<typeof vi.fn>,
    method: string,
    pathname: string,
    options: {
      body?: unknown
      query?: Record<string, string>
    } = {},
  ) {
    const [calledUrl, init] = fetchMock.mock.calls[0] as [string, RequestInit]
    const url = new URL(calledUrl)
    expect(url.pathname).toBe(`/api/v1${pathname}`)
    expect(init.method).toBe(method)
    if (options.query) {
      for (const [key, value] of Object.entries(options.query)) {
        expect(url.searchParams.get(key)).toBe(value)
      }
    } else {
      expect(url.search).toBe('')
    }
    if (options.body === undefined) {
      expect(init.body).toBeUndefined()
    } else {
      expect(init.body).toBe(JSON.stringify(options.body))
    }
  }

  it('maps every phase 4 method to its HTTP method, path, query and body', async () => {
    const cases: Array<{
      name: string
      run: (client: HttpAqbClient) => Promise<unknown>
      method: string
      pathname: string
      body?: unknown
      query?: Record<string, string>
    }> = [
      {
        name: 'documents.list',
        run: (client) =>
          client.documents.list({
            bank_id: 'bank-1',
            page: 2,
            page_size: 10,
          }),
        method: 'GET',
        pathname: '/documents',
        query: { bank_id: 'bank-1', page: '2', page_size: '10' },
      },
      {
        name: 'documents.get',
        run: (client) => client.documents.get('document-1'),
        method: 'GET',
        pathname: '/documents/document-1',
      },
      {
        name: 'documents.create',
        run: (client) =>
          client.documents.create({
            filename: 'doc.pdf',
            content_base64: 'JVBERi0=',
            auto_parse: true,
          }),
        method: 'POST',
        pathname: '/documents',
        body: {
          filename: 'doc.pdf',
          content_base64: 'JVBERi0=',
          auto_parse: true,
        },
      },
      {
        name: 'documents.delete',
        run: (client) => client.documents.delete('document-1'),
        method: 'DELETE',
        pathname: '/documents/document-1',
      },
      {
        name: 'documents.parse',
        run: (client) =>
          client.documents.parse('document-1', { force: true }),
        method: 'POST',
        pathname: '/documents/document-1/parse',
        body: { force: true },
      },
      {
        name: 'documents.ocr',
        run: (client) =>
          client.documents.ocr('document-1', { ocr_languages: 'eng' }),
        method: 'POST',
        pathname: '/documents/document-1/ocr',
        body: { ocr_languages: 'eng' },
      },
      {
        name: 'documents.listPages',
        run: (client) => client.documents.listPages('document-1', 2, 10),
        method: 'GET',
        pathname: '/documents/document-1/pages',
        query: { page: '2', page_size: '10' },
      },
      {
        name: 'documents.getPage',
        run: (client) => client.documents.getPage('document-1', 3),
        method: 'GET',
        pathname: '/documents/document-1/pages/3',
      },
      {
        name: 'documents.capabilities',
        run: (client) => client.documents.capabilities(),
        method: 'GET',
        pathname: '/documents/capabilities',
      },
      {
        name: 'jobs.list',
        run: (client) =>
          client.jobs.list({ kind: 'document_parse', status: 'pending' }),
        method: 'GET',
        pathname: '/jobs',
        query: { kind: 'document_parse', status: 'pending' },
      },
      {
        name: 'jobs.get',
        run: (client) => client.jobs.get('job-1'),
        method: 'GET',
        pathname: '/jobs/job-1',
      },
      {
        name: 'jobs.logs',
        run: (client) => client.jobs.logs('job-1', 2, 5),
        method: 'GET',
        pathname: '/jobs/job-1/logs',
        query: { page: '2', page_size: '5' },
      },
      {
        name: 'jobs.cancel',
        run: (client) => client.jobs.cancel('job-1'),
        method: 'POST',
        pathname: '/jobs/job-1/cancel',
      },
      {
        name: 'questions.importAsync',
        run: (client) =>
          client.questions.importAsync({
            bank_id: 'bank-1',
            filename: 'questions.json',
            content_base64: 'e30=',
          }),
        method: 'POST',
        pathname: '/questions/import-jobs',
        body: {
          bank_id: 'bank-1',
          filename: 'questions.json',
          content_base64: 'e30=',
        },
      },
      {
        name: 'questions.exportAsync',
        run: (client) =>
          client.questions.exportAsync({
            format: 'json',
            filter: { bank_id: 'bank-1' },
          }),
        method: 'POST',
        pathname: '/questions/export-jobs',
        body: {
          format: 'json',
          filter: { bank_id: 'bank-1' },
        },
      },
      {
        name: 'exports.list',
        run: (client) =>
          client.exports.list({ page: 2, page_size: 5 }),
        method: 'GET',
        pathname: '/exports',
        query: { page: '2', page_size: '5' },
      },
      {
        name: 'exports.get',
        run: (client) => client.exports.get('export-1'),
        method: 'GET',
        pathname: '/exports/export-1',
      },
      {
        name: 'exports.delete',
        run: (client) => client.exports.delete('export-1'),
        method: 'DELETE',
        pathname: '/exports/export-1',
      },
      {
        name: 'ai.providers.list',
        run: (client) => client.ai.providers.list(),
        method: 'GET',
        pathname: '/ai/providers',
      },
      {
        name: 'ai.providers.get',
        run: (client) => client.ai.providers.get('provider-1'),
        method: 'GET',
        pathname: '/ai/providers/provider-1',
      },
      {
        name: 'ai.providers.create',
        run: (client) =>
          client.ai.providers.create({
            name: 'Provider',
            base_url: 'http://localhost:1234/v1',
          }),
        method: 'POST',
        pathname: '/ai/providers',
        body: {
          name: 'Provider',
          base_url: 'http://localhost:1234/v1',
        },
      },
      {
        name: 'ai.providers.update',
        run: (client) =>
          client.ai.providers.update('provider-1', {
            name: 'Provider',
            base_url: 'http://localhost:1234/v1',
            enabled: false,
          }),
        method: 'PUT',
        pathname: '/ai/providers/provider-1',
        body: {
          name: 'Provider',
          base_url: 'http://localhost:1234/v1',
          enabled: false,
        },
      },
      {
        name: 'ai.providers.delete',
        run: (client) => client.ai.providers.delete('provider-1', true),
        method: 'DELETE',
        pathname: '/ai/providers/provider-1',
        query: { force: 'true' },
      },
      {
        name: 'ai.providers.test',
        run: (client) =>
          client.ai.providers.test('provider-1', {
            checks: ['connectivity'],
          }),
        method: 'POST',
        pathname: '/ai/providers/provider-1/test',
        body: { checks: ['connectivity'] },
      },
      {
        name: 'ai.models.list',
        run: (client) => client.ai.models.list('provider-1'),
        method: 'GET',
        pathname: '/ai/models',
        query: { provider_id: 'provider-1' },
      },
      {
        name: 'ai.models.get',
        run: (client) => client.ai.models.get('model-1'),
        method: 'GET',
        pathname: '/ai/models/model-1',
      },
      {
        name: 'ai.models.create',
        run: (client) =>
          client.ai.models.create({
            provider_id: 'provider-1',
            model_name: 'model',
          }),
        method: 'POST',
        pathname: '/ai/models',
        body: { provider_id: 'provider-1', model_name: 'model' },
      },
      {
        name: 'ai.models.update',
        run: (client) =>
          client.ai.models.update('model-1', {
            model_name: 'model',
            enabled: true,
          }),
        method: 'PUT',
        pathname: '/ai/models/model-1',
        body: { model_name: 'model', enabled: true },
      },
      {
        name: 'ai.models.delete',
        run: (client) => client.ai.models.delete('model-1'),
        method: 'DELETE',
        pathname: '/ai/models/model-1',
        query: { force: 'false' },
      },
      {
        name: 'ai.bindings.get',
        run: (client) => client.ai.bindings.get(),
        method: 'GET',
        pathname: '/ai/bindings',
      },
      {
        name: 'ai.bindings.set',
        run: (client) =>
          client.ai.bindings.set({ question_generation: 'model-1' }),
        method: 'PUT',
        pathname: '/ai/bindings',
        body: { bindings: { question_generation: 'model-1' } },
      },
      {
        name: 'ai.usage.list',
        run: (client) =>
          client.ai.usage.list({ provider_id: 'provider-1' }),
        method: 'GET',
        pathname: '/ai/usage',
        query: { provider_id: 'provider-1' },
      },
      {
        name: 'ai.knowledgeExtractions.create',
        run: (client) =>
          client.ai.knowledgeExtractions.create({
            bank_id: 'bank-1',
            document_id: 'document-1',
          }),
        method: 'POST',
        pathname: '/ai/knowledge-extractions',
        body: { bank_id: 'bank-1', document_id: 'document-1' },
      },
      {
        name: 'ai.generations.list',
        run: (client) =>
          client.ai.generations.list({
            task_type: 'question_generation',
            status: 'succeeded',
          }),
        method: 'GET',
        pathname: '/ai/generations',
        query: {
          task_type: 'question_generation',
          status: 'succeeded',
        },
      },
      {
        name: 'ai.generations.create',
        run: (client) =>
          client.ai.generations.create({
            bank_id: 'bank-1',
            knowledge_point_ids: ['kp-1'],
          }),
        method: 'POST',
        pathname: '/ai/generations',
        body: { bank_id: 'bank-1', knowledge_point_ids: ['kp-1'] },
      },
      {
        name: 'ai.generations.get',
        run: (client) => client.ai.generations.get('generation-1'),
        method: 'GET',
        pathname: '/ai/generations/generation-1',
      },
      {
        name: 'ai.generations.confirm',
        run: (client) =>
          client.ai.generations.confirm('generation-1', {
            question_ids: ['question-1'],
          }),
        method: 'POST',
        pathname: '/ai/generations/generation-1/confirm',
        body: { question_ids: ['question-1'] },
      },
      {
        name: 'ai.generations.reject',
        run: (client) =>
          client.ai.generations.reject('generation-1', {
            question_ids: ['question-1'],
            reason: 'bad',
          }),
        method: 'POST',
        pathname: '/ai/generations/generation-1/reject',
        body: { question_ids: ['question-1'], reason: 'bad' },
      },
      {
        name: 'questions.review',
        run: (client) =>
          client.questions.review('question-1', {
            expected_revision: 1,
            action: 'confirm',
          }),
        method: 'POST',
        pathname: '/questions/question-1/review',
        body: { expected_revision: 1, action: 'confirm' },
      },
      {
        name: 'questions.reviews',
        run: (client) => client.questions.reviews('question-1'),
        method: 'GET',
        pathname: '/questions/question-1/reviews',
      },
    ]

    for (const testCase of cases) {
      const fetchMock = stubFetch({})
      const client = new HttpAqbClient('http://test/api/v1')

      await testCase.run(client)

      expect(
        fetchMock,
        `unexpected request for ${testCase.name}`,
      ).toHaveBeenCalledTimes(1)
      expectRequest(fetchMock, testCase.method, testCase.pathname, {
        body: testCase.body,
        query: testCase.query,
      })
      vi.unstubAllGlobals()
    }
  })

  it('passes Base64 upload and page image payloads through unchanged', async () => {
    const upload = {
      filename: 'doc.pdf',
      content_base64: 'JVBERi0xLjQK',
      auto_parse: true,
    }
    const uploadFetch = stubFetch({ id: 'document-1' })
    const client = new HttpAqbClient('http://test/api/v1')
    await client.documents.create(upload)
    expectRequest(uploadFetch, 'POST', '/documents', { body: upload })

    const pageFetch = stubFetch({
      page_no: 1,
      text: 'page text',
      image_base64: 'aW1hZ2U=',
      image_mime_type: 'image/png',
    })
    const page = await client.documents.getPage('document-1', 1)
    expect(page.image_base64).toBe('aW1hZ2U=')
    expect(page.image_mime_type).toBe('image/png')
    expectRequest(pageFetch, 'GET', '/documents/document-1/pages/1')
  })

  it('maps phase 4 business errors with code, status and request id', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn().mockResolvedValue(
        jsonResponse(
          {
            code: 40905,
            message: '该 AI 用途尚未绑定模型',
            data: null,
            request_id: 'request-40905',
          },
          409,
        ),
      ),
    )

    await expect(
      new HttpAqbClient('http://test/api/v1').ai.generations.confirm(
        'generation-1',
        { all: true },
      ),
    ).rejects.toMatchObject({
      name: 'AqbClientError',
      message: '该 AI 用途尚未绑定模型',
      code: 40905,
      status: 409,
      requestId: 'request-40905',
    })
  })
  it('downloads export files with content type and disposition', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn().mockResolvedValue(
        new Response('[]', {
          status: 200,
          headers: {
            'Content-Type': 'application/json',
            'Content-Disposition': 'attachment; filename="questions-export-1.json"',
          },
        }),
      ),
    )
    const file = await new HttpAqbClient('http://test/api/v1').exports.download(
      'export-1',
    )
    expect(file).toEqual({
      filename: 'questions-export-1.json',
      mime_type: 'application/json',
      content_base64: 'W10=',
    })
  })

})
