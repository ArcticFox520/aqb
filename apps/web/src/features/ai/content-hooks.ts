import { useMemo } from 'react'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useAqbClient } from '@/lib/client-context'
import type {
  AiProbeRequest,
  AiUsageFilter,
  CreateGeneration,
  CreateKnowledgeExtraction,
  CreateModel,
  CreateProvider,
  Generation,
  GenerationFilter,
  GenerationReviewRequest,
  GenerationStatus,
  UpdateModel,
  UpdateProvider,
} from '@/lib/contracts/ai'
import type { Page } from '@/lib/contracts/content'
import { invalidatePrefix, queryKeys } from '@/lib/query-keys'

export const ACTIVE_GENERATION_POLL_INTERVAL_MS = 2_000

export function isGenerationActive(status: GenerationStatus): boolean {
  return status === 'pending' || status === 'running'
}

export function generationsRefetchInterval(
  data?: Page<Generation>,
): number | false {
  return data?.items.some((generation) =>
    isGenerationActive(generation.status),
  )
    ? ACTIVE_GENERATION_POLL_INTERVAL_MS
    : false
}

export function generationRefetchInterval(
  generation?: Pick<Generation, 'status'>,
): number | false {
  return generation !== undefined && isGenerationActive(generation.status)
    ? ACTIVE_GENERATION_POLL_INTERVAL_MS
    : false
}

export function useProviders() {
  const client = useAqbClient()
  return useQuery({
    queryKey: queryKeys.ai.providers.list(),
    queryFn: () => client.ai.providers.list(),
  })
}

export function useModels(providerId?: string | null) {
  const client = useAqbClient()
  return useQuery({
    queryKey: queryKeys.ai.models.list(providerId),
    queryFn: () => client.ai.models.list(providerId ?? undefined),
  })
}

export function useBindings() {
  const client = useAqbClient()
  return useQuery({
    queryKey: queryKeys.ai.bindings.current(),
    queryFn: () => client.ai.bindings.get(),
  })
}

export function useUsage(filter: AiUsageFilter = {}) {
  const client = useAqbClient()
  return useQuery({
    queryKey: queryKeys.ai.usage.list(filter),
    queryFn: () => client.ai.usage.list(filter),
  })
}

export function useGenerations(filter: GenerationFilter = {}) {
  const client = useAqbClient()
  return useQuery({
    queryKey: queryKeys.ai.generations.list(filter),
    queryFn: () => client.ai.generations.list(filter),
    refetchInterval: (query) =>
      generationsRefetchInterval(query.state.data),
  })
}

export function useGeneration(
  id?: string,
  options: { poll?: boolean } = {},
) {
  const client = useAqbClient()
  return useQuery({
    queryKey: queryKeys.ai.generations.detail(id ?? ''),
    queryFn: () => client.ai.generations.get(id ?? ''),
    enabled: Boolean(id),
    refetchInterval: (query) =>
      options.poll === false
        ? false
        : generationRefetchInterval(query.state.data),
  })
}

export function useAiInvalidation() {
  const queryClient = useQueryClient()
  return useMemo(
    () => ({
      providers: () =>
        invalidatePrefix(queryClient, queryKeys.ai.providers.all),
      models: () =>
        invalidatePrefix(queryClient, queryKeys.ai.models.all),
      bindings: () =>
        invalidatePrefix(queryClient, queryKeys.ai.bindings.all),
      usage: () => invalidatePrefix(queryClient, queryKeys.ai.usage.all),
      generations: () =>
        invalidatePrefix(queryClient, queryKeys.ai.generations.all),
      jobs: () => invalidatePrefix(queryClient, queryKeys.jobs.all),
      questions: () =>
        invalidatePrefix(queryClient, queryKeys.questions.all),
      knowledgePoints: () =>
        invalidatePrefix(queryClient, queryKeys.knowledgePoints.all),
    }),
    [queryClient],
  )
}

export function useCreateProvider() {
  const client = useAqbClient()
  const invalidate = useAiInvalidation()
  return useMutation({
    mutationFn: (request: CreateProvider) =>
      client.ai.providers.create(request),
    onSuccess: () => invalidate.providers(),
  })
}

export function useUpdateProvider() {
  const client = useAqbClient()
  const invalidate = useAiInvalidation()
  return useMutation({
    mutationFn: ({
      id,
      request,
    }: {
      id: string
      request: UpdateProvider
    }) => client.ai.providers.update(id, request),
    onSuccess: () => invalidate.providers(),
  })
}

export function useDeleteProvider() {
  const client = useAqbClient()
  const invalidate = useAiInvalidation()
  return useMutation({
    mutationFn: ({ id, force }: { id: string; force?: boolean }) =>
      client.ai.providers.delete(id, force),
    onSuccess: () =>
      Promise.all([
        invalidate.providers(),
        invalidate.models(),
        invalidate.bindings(),
      ]),
  })
}

export function useTestProvider() {
  const client = useAqbClient()
  const invalidate = useAiInvalidation()
  return useMutation({
    mutationFn: ({
      id,
      request,
    }: {
      id: string
      request?: AiProbeRequest
    }) => client.ai.providers.test(id, request),
    onSuccess: () =>
      Promise.all([
        invalidate.providers(),
        invalidate.models(),
        invalidate.usage(),
      ]),
  })
}

export function useCreateModel() {
  const client = useAqbClient()
  const invalidate = useAiInvalidation()
  return useMutation({
    mutationFn: (request: CreateModel) => client.ai.models.create(request),
    onSuccess: () =>
      Promise.all([invalidate.models(), invalidate.bindings()]),
  })
}

export function useUpdateModel() {
  const client = useAqbClient()
  const invalidate = useAiInvalidation()
  return useMutation({
    mutationFn: ({
      id,
      request,
    }: {
      id: string
      request: UpdateModel
    }) => client.ai.models.update(id, request),
    onSuccess: () =>
      Promise.all([invalidate.models(), invalidate.bindings()]),
  })
}

export function useDeleteModel() {
  const client = useAqbClient()
  const invalidate = useAiInvalidation()
  return useMutation({
    mutationFn: ({ id, force }: { id: string; force?: boolean }) =>
      client.ai.models.delete(id, force),
    onSuccess: () =>
      Promise.all([invalidate.models(), invalidate.bindings()]),
  })
}

export function useSetBindings() {
  const client = useAqbClient()
  const invalidate = useAiInvalidation()
  return useMutation({
    mutationFn: (bindings: Record<string, string | null>) =>
      client.ai.bindings.set(bindings),
    onSuccess: () => invalidate.bindings(),
  })
}

export function useCreateKnowledgeExtraction() {
  const client = useAqbClient()
  const invalidate = useAiInvalidation()
  return useMutation({
    mutationFn: (request: CreateKnowledgeExtraction) =>
      client.ai.knowledgeExtractions.create(request),
    onSuccess: () =>
      Promise.all([
        invalidate.generations(),
        invalidate.jobs(),
        invalidate.knowledgePoints(),
      ]),
  })
}

export function useCreateGeneration() {
  const client = useAqbClient()
  const invalidate = useAiInvalidation()
  return useMutation({
    mutationFn: (request: CreateGeneration) =>
      client.ai.generations.create(request),
    onSuccess: () =>
      Promise.all([
        invalidate.generations(),
        invalidate.jobs(),
        invalidate.questions(),
      ]),
  })
}

export function useConfirmGeneration() {
  const client = useAqbClient()
  const invalidate = useAiInvalidation()
  return useMutation({
    mutationFn: ({
      id,
      request,
    }: {
      id: string
      request?: GenerationReviewRequest
    }) => client.ai.generations.confirm(id, request),
    onSuccess: () =>
      Promise.all([invalidate.generations(), invalidate.questions()]),
  })
}

export function useRejectGeneration() {
  const client = useAqbClient()
  const invalidate = useAiInvalidation()
  return useMutation({
    mutationFn: ({
      id,
      request,
    }: {
      id: string
      request: GenerationReviewRequest
    }) => client.ai.generations.reject(id, request),
    onSuccess: () =>
      Promise.all([invalidate.generations(), invalidate.questions()]),
  })
}
