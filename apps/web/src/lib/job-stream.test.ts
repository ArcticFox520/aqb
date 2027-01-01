import { afterEach, describe, expect, it, vi } from 'vitest'
import { HttpAqbClient } from './http-client'
import {
  SseParser,
  isTerminalJobStreamEvent,
  parseJobStreamEvent,
  readSseStream,
} from './job-stream'

function streamResponse(chunks: string[], status = 200): Response {
  const encoder = new TextEncoder()
  const body = new ReadableStream<Uint8Array>({
    start(controller) {
      for (const chunk of chunks) {
        controller.enqueue(encoder.encode(chunk))
      }
      controller.close()
    },
  })
  return new Response(body, {
    status,
    headers: { 'Content-Type': 'text/event-stream' },
  })
}

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json' },
  })
}

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('SseParser', () => {
  it('parses events split across arbitrary chunks', () => {
    const parser = new SseParser()
    const chunks = [
      ': keep-alive\r\n\r\n',
      'id: 7\r\nevent: progress\r\ndata: {"pro',
      'gress": 50}\r\n\r\n',
    ]
    const events = chunks.flatMap((chunk) => parser.push(chunk))
    expect(events).toEqual([
      {
        event: 'progress',
        id: 7,
        data: '{"progress": 50}',
      },
    ])
    expect(parser.lastEventId).toBe(7)
  })

  it('supports multi-line data, comments and a final event without blank line', () => {
    const parser = new SseParser()
    expect(parser.push(': comment\n')).toEqual([])
    const events = parser.push(
      'id: 12\nevent: log\ndata: first\ndata: second\n\n',
    )
    expect(events).toEqual([
      { event: 'log', id: 12, data: 'first\nsecond' },
    ])
    parser.push('id: 13\nevent: started\ndata: tail')
    expect(parser.finish()).toEqual([
      { event: 'started', id: 13, data: 'tail' },
    ])
  })
})

describe('parseJobStreamEvent', () => {
  it('parses snapshots and job events', () => {
    const snapshot = parseJobStreamEvent({
      event: 'snapshot',
      id: 3,
      data: JSON.stringify({
        job: { id: 'job-1', status: 'running', progress: 40 },
        logs: [{ id: 'log-1', message: 'safe' }],
        latest_event_id: 3,
      }),
    })
    expect(snapshot).toMatchObject({
      type: 'snapshot',
      id: 3,
      snapshot: {
        job: { id: 'job-1', status: 'running', progress: 40 },
        latest_event_id: 3,
      },
    })
    expect(isTerminalJobStreamEvent(snapshot!)).toBe(false)

    const event = parseJobStreamEvent({
      event: 'succeeded',
      id: 4,
      data: JSON.stringify({
        id: 4,
        job_id: 'job-1',
        event_type: 'succeeded',
        payload: { status: 'succeeded' },
        created_at: 100,
      }),
    })
    expect(event).toMatchObject({
      type: 'event',
      id: 4,
      event: {
        id: 4,
        job_id: 'job-1',
        event_type: 'succeeded',
      },
    })
    expect(isTerminalJobStreamEvent(event!)).toBe(true)
    expect(
      isTerminalJobStreamEvent({
        type: 'snapshot',
        id: 5,
        snapshot: {
          job: { status: 'failed' },
          logs: [],
          latest_event_id: 5,
        } as never,
      }),
    ).toBe(true)
  })

  it('turns malformed stream payloads into error events', () => {
    expect(
      parseJobStreamEvent({ event: 'snapshot', id: 1, data: 'not-json' }),
    ).toMatchObject({ type: 'error', id: 1 })
    expect(
      parseJobStreamEvent({ event: 'progress', id: 2, data: '{}' }),
    ).toMatchObject({ type: 'error', id: 2 })
    expect(
      parseJobStreamEvent({
        event: 'error',
        id: 3,
        data: JSON.stringify({ message: '读取失败' }),
      }),
    ).toEqual({ type: 'error', id: 3, message: '读取失败' })
  })
})

describe('readSseStream', () => {
  it('decodes a chunked stream and emits parsed events', async () => {
    const encoder = new TextEncoder()
    const stream = new ReadableStream<Uint8Array>({
      start(controller) {
        controller.enqueue(
          encoder.encode('id: 1\nevent: snapshot\ndata: {"job":{"id":"job-1"}}\n'),
        )
        controller.enqueue(encoder.encode('\n'))
        controller.close()
      },
    })
    const events: unknown[] = []
    await readSseStream(stream, (event) => events.push(event))
    expect(events).toEqual([
      {
        event: 'snapshot',
        id: 1,
        data: '{"job":{"id":"job-1"}}',
      },
    ])
  })
})

describe('HttpAqbClient.jobs.subscribe', () => {
  it('sends Last-Event-ID and emits stream events', async () => {
    const fetchMock = vi.fn().mockResolvedValue(
      streamResponse([
        'id: 4\nevent: snapshot\ndata: {"job":{"id":"job-1","status":"running"},"logs":[],"latest_event_id":4}\n\n',
        'id: 5\nevent: progress\ndata: {"id":5,"job_id":"job-1","event_type":"progress","payload":{"progress":50},"created_at":10}\n\n',
      ]),
    )
    vi.stubGlobal('fetch', fetchMock)
    const onEvent = vi.fn()

    await new HttpAqbClient('http://test/api/v1').jobs.subscribe('job-1', {
      lastEventId: 3,
      onEvent,
    })

    expect(fetchMock).toHaveBeenCalledWith(
      'http://test/api/v1/jobs/job-1/events',
      expect.objectContaining({
        method: 'GET',
        credentials: 'same-origin',
        headers: expect.objectContaining({
          Accept: 'text/event-stream',
          'Last-Event-ID': '3',
        }),
      }),
    )
    expect(onEvent).toHaveBeenCalledTimes(2)
    expect(onEvent.mock.calls[0]?.[0]).toMatchObject({
      type: 'snapshot',
      id: 4,
    })
    expect(onEvent.mock.calls[1]?.[0]).toMatchObject({
      type: 'event',
      id: 5,
      event: { event_type: 'progress' },
    })
  })

  it('surfaces envelope errors such as 401', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn().mockResolvedValue(
        jsonResponse(
          {
            code: 40101,
            message: '未授权',
            data: null,
            request_id: 'request-401',
          },
          401,
        ),
      ),
    )

    await expect(
      new HttpAqbClient('http://test/api/v1').jobs.subscribe('job-1', {
        onEvent: vi.fn(),
      }),
    ).rejects.toMatchObject({
      name: 'AqbClientError',
      code: 40101,
      requestId: 'request-401',
      status: 401,
      message: '未授权',
    })
  })

  it('treats aborts as clean completion and network failures as errors', async () => {
    const controller = new AbortController()
    controller.abort()
    vi.stubGlobal(
      'fetch',
      vi.fn().mockRejectedValue(new DOMException('Aborted', 'AbortError')),
    )
    await expect(
      new HttpAqbClient('http://test/api/v1').jobs.subscribe('job-1', {
        onEvent: vi.fn(),
        signal: controller.signal,
      }),
    ).resolves.toBeUndefined()

    vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new Error('offline')))
    await expect(
      new HttpAqbClient('http://test/api/v1').jobs.subscribe('job-1', {
        onEvent: vi.fn(),
      }),
    ).rejects.toMatchObject({ name: 'AqbClientError' })
  })
})
