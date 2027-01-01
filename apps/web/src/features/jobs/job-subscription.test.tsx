import type { PropsWithChildren } from 'react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, renderHook, screen, waitFor } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import { Route, Routes } from 'react-router-dom'
import { AqbClientProvider } from '@/components/aqb-client-provider'
import type { AqbClient } from '@/lib/api-contract'
import type {
  Job,
  JobLog,
  JobStreamEvent,
  JobSubscriptionOptions,
} from '@/lib/contracts/jobs'
import { queryKeys } from '@/lib/query-keys'
import { DocumentDetailPage } from '@/features/documents/document-detail-page'
import { makeMockClient, mockDocument, mockJob } from '@/test/mock-client'
import { renderWithClient } from '@/test/render'
import {
  useJobSubscription,
  useJobSubscriptions,
} from './use-job-subscription'

interface PendingCall {
  id: string
  options: JobSubscriptionOptions
  resolve: () => void
  reject: (error: unknown) => void
}

function controllableSubscribe() {
  const calls: PendingCall[] = []
  const subscribe = vi.fn(
    (id: string, options: JobSubscriptionOptions) =>
      new Promise<void>((resolve, reject) => {
        calls.push({ id, options, resolve, reject })
        options.signal?.addEventListener(
          'abort',
          () => resolve(),
          { once: true },
        )
      }),
  )
  return { calls, subscribe }
}

function createQueryClient() {
  return new QueryClient({
    defaultOptions: { queries: { retry: false } },
  })
}

function createWrapper(client: AqbClient, queryClient: QueryClient) {
  return function Wrapper({ children }: PropsWithChildren) {
    return (
      <QueryClientProvider client={queryClient}>
        <AqbClientProvider client={client}>{children}</AqbClientProvider>
      </QueryClientProvider>
    )
  }
}

function snapshotEvent(
  id: number,
  jobOverrides: Partial<Job> = {},
  logs: JobLog[] = [],
): JobStreamEvent {
  return {
    type: 'snapshot',
    id,
    snapshot: {
      job: mockJob({ id: 'job-1', status: 'running', ...jobOverrides }),
      logs,
      latest_event_id: id,
    },
  }
}

function jobEvent(
  id: number,
  eventType: string,
  payload: unknown = {},
): JobStreamEvent {
  return {
    type: 'event',
    id,
    event: {
      id,
      job_id: 'job-1',
      event_type: eventType,
      payload,
      created_at: 100 + id,
    },
  }
}

describe('useJobSubscription', () => {
  it('reconnects with the last event id and stops after terminal', async () => {
    const { calls, subscribe } = controllableSubscribe()
    const client = makeMockClient({ jobs: { subscribe } })
    const queryClient = createQueryClient()
    const onEvent = vi.fn()
    const onTerminal = vi.fn()
    const onFallback = vi.fn()
    const { result, unmount } = renderHook(
      () =>
        useJobSubscription('job-1', {
          onEvent,
          onTerminal,
          onFallback,
          reconnectBaseDelayMs: 5,
          reconnectMaxDelayMs: 10,
        }),
      { wrapper: createWrapper(client, queryClient) },
    )

    await waitFor(() => expect(subscribe).toHaveBeenCalledTimes(1))
    await waitFor(() => expect(result.current).toBe('connecting'))
    expect(calls[0]?.options.lastEventId).toBeNull()
    expect(queryKeys.jobs.logsAll('job-1')).toEqual([
      'jobs',
      'detail',
      'job-1',
      'logs',
    ])

    await act(async () => {
      calls[0]?.options.onEvent(
        snapshotEvent(1, { progress: 20 }, []),
      )
    })
    expect(result.current).toBe('subscribed')
    expect(onEvent).toHaveBeenCalledTimes(1)
    expect(
      queryClient.getQueryData<Job>(queryKeys.jobs.detail('job-1')),
    ).toMatchObject({ status: 'running', progress: 20 })

    await act(async () => {
      calls[0]?.resolve()
    })
    await waitFor(() => expect(result.current).toBe('polling'))
    expect(onFallback).toHaveBeenCalledWith('job-1')
    await waitFor(() => expect(subscribe).toHaveBeenCalledTimes(2))
    expect(calls[1]?.options.lastEventId).toBe(1)

    await act(async () => {
      calls[1]?.options.onEvent(
        jobEvent(2, 'progress', { status: 'running', progress: 70 }),
      )
    })
    expect(result.current).toBe('subscribed')
    expect(
      queryClient.getQueryData<Job>(queryKeys.jobs.detail('job-1')),
    ).toMatchObject({ progress: 70 })

    await act(async () => {
      calls[1]?.options.onEvent(
        jobEvent(3, 'succeeded', { status: 'succeeded', progress: 100 }),
      )
    })
    await waitFor(() => expect(onTerminal).toHaveBeenCalledTimes(1))
    expect(result.current).toBe('subscribed')
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 30))
    })
    expect(subscribe).toHaveBeenCalledTimes(2)
    unmount()
  })

  it('falls back to polling on connection failure and recovers on reconnect', async () => {
    const { calls, subscribe } = controllableSubscribe()
    const client = makeMockClient({ jobs: { subscribe } })
    const queryClient = createQueryClient()
    const onFallback = vi.fn()
    const { result, unmount } = renderHook(
      () =>
        useJobSubscription('job-1', {
          onFallback,
          reconnectBaseDelayMs: 5,
          reconnectMaxDelayMs: 10,
        }),
      { wrapper: createWrapper(client, queryClient) },
    )

    await waitFor(() => expect(subscribe).toHaveBeenCalledTimes(1))
    await act(async () => {
      calls[0]?.reject(new Error('offline'))
    })
    await waitFor(() => expect(result.current).toBe('polling'))
    expect(onFallback).toHaveBeenCalledWith('job-1')
    await waitFor(() => expect(subscribe).toHaveBeenCalledTimes(2))
    expect(calls[1]?.options.lastEventId).toBeNull()

    await act(async () => {
      calls[1]?.options.onEvent(snapshotEvent(1, { progress: 30 }))
    })
    expect(result.current).toBe('subscribed')
    unmount()
  })

  it('aggregates subscriptions for a list of unique active jobs', async () => {
    const { calls, subscribe } = controllableSubscribe()
    const client = makeMockClient({ jobs: { subscribe } })
    const queryClient = createQueryClient()
    const onFallback = vi.fn()
    const { result, unmount } = renderHook(
      () =>
        useJobSubscriptions(['job-2', 'job-1', 'job-2'], {
          onFallback,
          reconnectBaseDelayMs: 5,
          reconnectMaxDelayMs: 10,
        }),
      { wrapper: createWrapper(client, queryClient) },
    )

    await waitFor(() => expect(subscribe).toHaveBeenCalledTimes(2))
    expect(calls.map((call) => call.id).sort()).toEqual(['job-1', 'job-2'])
    expect(result.current).toBe('connecting')
    await act(async () => {
      for (const call of calls) {
        call.options.onEvent(snapshotEvent(1, { progress: 10 }))
      }
    })
    expect(result.current).toBe('subscribed')

    await act(async () => {
      calls[0]?.resolve()
    })
    await waitFor(() => expect(result.current).toBe('polling'))
    expect(onFallback).toHaveBeenCalledTimes(1)
    unmount()
  })
})

describe('page subscription integration', () => {
  it('applies SSE snapshots and terminal events on the document page without polling', async () => {
    const { calls, subscribe } = controllableSubscribe()
    const running = mockJob({
      id: 'job-1',
      status: 'running',
      progress: 10,
      updated_at: 1,
    })
    const succeeded = mockJob({
      id: 'job-1',
      status: 'succeeded',
      progress: 100,
      updated_at: 2,
    })
    const jobsGet = vi
      .fn()
      .mockResolvedValueOnce(running)
      .mockResolvedValue(succeeded)
    const documentsGet = vi
      .fn()
      .mockResolvedValueOnce(
        mockDocument({
          id: 'document-1',
          status: 'queued',
          latest_job_id: 'job-1',
        }),
      )
      .mockResolvedValue(
        mockDocument({
          id: 'document-1',
          status: 'parsed',
          latest_job_id: 'job-1',
        }),
      )
    const client = makeMockClient({
      documents: { get: documentsGet },
      jobs: { get: jobsGet, subscribe },
    })
    const view = renderWithClient(
      <Routes>
        <Route
          path="/documents/:id"
          element={<DocumentDetailPage />}
        />
      </Routes>,
      client,
      { initialEntries: ['/documents/document-1'] },
    )

    expect(await screen.findByText(/进度 10%/)).toBeInTheDocument()
    await waitFor(() => expect(subscribe).toHaveBeenCalledTimes(1))
    await act(async () => {
      calls[0]?.options.onEvent(
        snapshotEvent(1, {
          id: 'job-1',
          status: 'running',
          progress: 40,
          updated_at: 2,
        }),
      )
    })
    expect(await screen.findByText(/进度 40%/)).toBeInTheDocument()

    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 2_300))
    })
    expect(jobsGet).toHaveBeenCalledTimes(1)

    await act(async () => {
      calls[0]?.options.onEvent(
        jobEvent(2, 'succeeded', {
          status: 'succeeded',
          progress: 100,
        }),
      )
    })
    expect(await screen.findByText(/进度 100%/)).toBeInTheDocument()
    expect(await screen.findByText('已解析')).toBeInTheDocument()
    await waitFor(() => expect(documentsGet.mock.calls.length).toBeGreaterThan(1))
    view.unmount()
  }, 10_000)
})
