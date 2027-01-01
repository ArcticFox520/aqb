import type { PropsWithChildren } from 'react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, renderHook, waitFor } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { AqbClientProvider } from '@/components/aqb-client-provider'
import type { AqbClient } from '@/lib/api-contract'
import { queryKeys } from '@/lib/query-keys'
import {
  makeMockClient,
  mockGeneration,
  mockJob,
} from '@/test/mock-client'
import {
  generationsRefetchInterval,
  generationRefetchInterval,
  useBindings,
  useCreateGeneration,
  useGenerations,
  useModels,
  useProviders,
  useUsage,
  useGeneration,
} from './ai/content-hooks'
import { useQuestionReviews } from './content/content-hooks'
import {
  useCreateDocument,
  useDocument,
  useDocumentCapabilities,
  useDocumentPage,
  useDocumentPages,
} from './documents/content-hooks'
import {
  isJobActive,
  jobRefetchInterval,
  jobsRefetchInterval,
  useJob,
  useJobLogs,
} from './jobs/content-hooks'

function createWrapper(client: AqbClient, queryClient: QueryClient) {
  return function Wrapper({ children }: PropsWithChildren) {
    return (
      <QueryClientProvider client={queryClient}>
        <AqbClientProvider client={client}>{children}</AqbClientProvider>
      </QueryClientProvider>
    )
  }
}

function createQueryClient() {
  return new QueryClient({
    defaultOptions: { queries: { retry: false } },
  })
}

describe('phase 4 hooks', () => {
  it('keeps id-dependent queries disabled without an id', async () => {
    const client = makeMockClient()
    const queryClient = createQueryClient()
    const { result } = renderHook(
      () => ({
        document: useDocument(),
        pages: useDocumentPages(),
        page: useDocumentPage(),
        job: useJob(),
        logs: useJobLogs(),
        generation: useGeneration(),
        reviews: useQuestionReviews(),
      }),
      { wrapper: createWrapper(client, queryClient) },
    )

    await act(async () => {
      await Promise.resolve()
    })

    expect(result.current.document.fetchStatus).toBe('idle')
    expect(result.current.pages.fetchStatus).toBe('idle')
    expect(result.current.page.fetchStatus).toBe('idle')
    expect(result.current.job.fetchStatus).toBe('idle')
    expect(result.current.logs.fetchStatus).toBe('idle')
    expect(result.current.generation.fetchStatus).toBe('idle')
    expect(result.current.reviews.fetchStatus).toBe('idle')
    expect(client.documents.get).not.toHaveBeenCalled()
    expect(client.documents.listPages).not.toHaveBeenCalled()
    expect(client.documents.getPage).not.toHaveBeenCalled()
    expect(client.jobs.get).not.toHaveBeenCalled()
    expect(client.jobs.logs).not.toHaveBeenCalled()
    expect(client.ai.generations.get).not.toHaveBeenCalled()
    expect(client.questions.reviews).not.toHaveBeenCalled()
  })

  it('fetches detail queries when ids are present', async () => {
    const client = makeMockClient()
    const queryClient = createQueryClient()
    const { result } = renderHook(
      () => ({
        document: useDocument('document-1'),
        pages: useDocumentPages('document-1', 1, 10),
        page: useDocumentPage('document-1', 2),
        job: useJob('job-1'),
        logs: useJobLogs('job-1', 1, 10),
        generation: useGeneration('generation-1'),
        reviews: useQuestionReviews('question-1'),
      }),
      { wrapper: createWrapper(client, queryClient) },
    )

    await waitFor(() => {
      expect(result.current.document.isSuccess).toBe(true)
      expect(result.current.pages.isSuccess).toBe(true)
      expect(result.current.page.isSuccess).toBe(true)
      expect(result.current.job.isSuccess).toBe(true)
      expect(result.current.logs.isSuccess).toBe(true)
      expect(result.current.generation.isSuccess).toBe(true)
      expect(result.current.reviews.isSuccess).toBe(true)
    })

    expect(client.documents.get).toHaveBeenCalledWith('document-1')
    expect(client.documents.listPages).toHaveBeenCalledWith(
      'document-1',
      1,
      10,
    )
    expect(client.documents.getPage).toHaveBeenCalledWith('document-1', 2)
    expect(client.jobs.get).toHaveBeenCalledWith('job-1')
    expect(client.jobs.logs).toHaveBeenCalledWith('job-1', 1, 10)
    expect(client.ai.generations.get).toHaveBeenCalledWith('generation-1')
    expect(client.questions.reviews).toHaveBeenCalledWith('question-1')
  })

  it('fetches list-style phase 4 queries', async () => {
    const client = makeMockClient()
    const queryClient = createQueryClient()
    const { result } = renderHook(
      () => ({
        providers: useProviders(),
        models: useModels('provider-1'),
        bindings: useBindings(),
        usage: useUsage({ provider_id: 'provider-1' }),
        generations: useGenerations({ status: 'succeeded' }),
        capabilities: useDocumentCapabilities(),
      }),
      { wrapper: createWrapper(client, queryClient) },
    )

    await waitFor(() => {
      expect(result.current.providers.isSuccess).toBe(true)
      expect(result.current.models.isSuccess).toBe(true)
      expect(result.current.bindings.isSuccess).toBe(true)
      expect(result.current.usage.isSuccess).toBe(true)
      expect(result.current.generations.isSuccess).toBe(true)
      expect(result.current.capabilities.isSuccess).toBe(true)
    })

    expect(client.ai.providers.list).toHaveBeenCalled()
    expect(client.ai.models.list).toHaveBeenCalledWith('provider-1')
    expect(client.ai.bindings.get).toHaveBeenCalled()
    expect(client.ai.usage.list).toHaveBeenCalledWith({
      provider_id: 'provider-1',
    })
    expect(client.ai.generations.list).toHaveBeenCalledWith({
      status: 'succeeded',
    })
    expect(client.documents.capabilities).toHaveBeenCalled()
  })

  it('invalidates dependent caches after mutations', async () => {
    const client = makeMockClient()
    const queryClient = createQueryClient()
    queryClient.setQueryData(queryKeys.documents.list(), {
      items: [],
      total: 0,
      page: 1,
      page_size: 20,
    })
    queryClient.setQueryData(queryKeys.jobs.list(), {
      items: [],
      total: 0,
      page: 1,
      page_size: 20,
    })
    queryClient.setQueryData(queryKeys.ai.generations.list(), {
      items: [],
      total: 0,
      page: 1,
      page_size: 20,
    })
    queryClient.setQueryData(queryKeys.questions.list(), {
      items: [],
      total: 0,
      page: 1,
      page_size: 20,
    })
    const wrapper = createWrapper(client, queryClient)
    const documentMutation = renderHook(() => useCreateDocument(), { wrapper })

    await act(async () => {
      await documentMutation.result.current.mutateAsync({
        filename: 'doc.pdf',
        content_base64: 'JVBERi0=',
      })
    })
    await waitFor(() => {
      expect(
        queryClient.getQueryState(queryKeys.documents.list())
          ?.isInvalidated,
      ).toBe(true)
      expect(
        queryClient.getQueryState(queryKeys.jobs.list())?.isInvalidated,
      ).toBe(true)
    })

    const generationMutation = renderHook(
      () => useCreateGeneration(),
      { wrapper },
    )
    await act(async () => {
      await generationMutation.result.current.mutateAsync({
        bank_id: 'bank-1',
        knowledge_point_ids: ['kp-1'],
      })
    })
    await waitFor(() => {
      expect(
        queryClient.getQueryState(queryKeys.ai.generations.list())
          ?.isInvalidated,
      ).toBe(true)
      expect(
        queryClient.getQueryState(queryKeys.jobs.list())?.isInvalidated,
      ).toBe(true)
      expect(
        queryClient.getQueryState(queryKeys.questions.list())
          ?.isInvalidated,
      ).toBe(true)
    })
  })

  it('enables polling only for non-terminal jobs and generations', () => {
    expect(isJobActive('pending')).toBe(true)
    expect(isJobActive('running')).toBe(true)
    expect(isJobActive('succeeded')).toBe(false)
    expect(isJobActive('partial')).toBe(false)
    expect(isJobActive('failed')).toBe(false)
    expect(isJobActive('cancelled')).toBe(false)
    expect(
      jobsRefetchInterval({
        items: [mockJob({ status: 'pending' })],
        total: 1,
        page: 1,
        page_size: 20,
      }),
    ).toBe(2_000)
    expect(
      jobsRefetchInterval({
        items: [mockJob({ status: 'succeeded' })],
        total: 1,
        page: 1,
        page_size: 20,
      }),
    ).toBe(false)
    expect(jobsRefetchInterval()).toBe(false)
    expect(jobRefetchInterval(mockJob({ status: 'running' }))).toBe(2_000)
    expect(jobRefetchInterval(mockJob({ status: 'failed' }))).toBe(false)
    expect(
      generationsRefetchInterval({
        items: [mockGeneration({ status: 'running' })],
        total: 1,
        page: 1,
        page_size: 20,
      }),
    ).toBe(2_000)
    expect(
      generationsRefetchInterval({
        items: [mockGeneration({ status: 'succeeded' })],
        total: 1,
        page: 1,
        page_size: 20,
      }),
    ).toBe(false)
    expect(generationRefetchInterval(mockGeneration({ status: 'pending' }))).toBe(
      2_000,
    )
    expect(
      generationRefetchInterval(mockGeneration({ status: 'cancelled' })),
    ).toBe(false)
  })
})
