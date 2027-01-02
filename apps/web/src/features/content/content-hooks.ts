import { useMemo } from 'react'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { AqbClientError } from '@/lib/api-contract'
import { useAqbClient } from '@/lib/client-context'
import type {
  BankStatus,
  KnowledgePointFilter,
  QuestionFilter,
  ReviewQuestion,
} from '@/lib/contracts/content'
import { invalidatePrefix, queryKeys } from '@/lib/query-keys'

export function useQuestionBanks(status?: BankStatus) {
  const client = useAqbClient()
  return useQuery({
    queryKey: queryKeys.banks.list(status),
    queryFn: () => client.questionBanks.list(status),
  })
}

export function useCategories(bankId?: string | null) {
  const client = useAqbClient()
  return useQuery({
    queryKey: queryKeys.categories.list({ bank_id: bankId ?? null }),
    queryFn: () => client.categories.list({ bank_id: bankId }),
    enabled: Boolean(bankId),
  })
}

export function useKnowledgePoints(
  filter: KnowledgePointFilter,
  enabled = true,
) {
  const client = useAqbClient()
  return useQuery({
    queryKey: queryKeys.knowledgePoints.list(filter),
    queryFn: () => client.knowledgePoints.list(filter),
    enabled,
  })
}

export function useTags() {
  const client = useAqbClient()
  return useQuery({
    queryKey: queryKeys.tags.list(),
    queryFn: () => client.tags.list(),
  })
}

export function useQuestions(filter: QuestionFilter) {
  const client = useAqbClient()
  return useQuery({
    queryKey: queryKeys.questions.list(filter),
    queryFn: () => client.questions.list(filter),
  })
}

export function useQuestion(id?: string) {
  const client = useAqbClient()
  return useQuery({
    queryKey: queryKeys.questions.detail(id ?? ''),
    queryFn: () => client.questions.get(id ?? ''),
    enabled: Boolean(id),
  })
}

export function useQuestionVersions(id?: string) {
  const client = useAqbClient()
  return useQuery({
    queryKey: queryKeys.questions.versions(id ?? ''),
    queryFn: () => client.questions.versions(id ?? ''),
    enabled: Boolean(id),
  })
}

export function useQuestionReviews(id?: string) {
  const client = useAqbClient()
  return useQuery({
    queryKey: queryKeys.questions.reviews(id ?? ''),
    queryFn: () => client.questions.reviews(id ?? ''),
    enabled: Boolean(id),
  })
}

export function useReviewQuestion() {
  const client = useAqbClient()
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: ({
      id,
      request,
    }: {
      id: string
      request: ReviewQuestion
    }) => client.questions.review(id, request),
    onSuccess: () =>
      Promise.all([
        invalidatePrefix(queryClient, queryKeys.questions.all),
        invalidatePrefix(queryClient, queryKeys.ai.generations.all),
      ]),
  })
}

export function useContentInvalidation() {
  const queryClient = useQueryClient()
  return useMemo(
    () => ({
      banks: () => invalidatePrefix(queryClient, queryKeys.banks.all),
      categories: () =>
        invalidatePrefix(queryClient, queryKeys.categories.all),
      knowledgePoints: () =>
        invalidatePrefix(queryClient, queryKeys.knowledgePoints.all),
      tags: () => invalidatePrefix(queryClient, queryKeys.tags.all),
      questions: () => invalidatePrefix(queryClient, queryKeys.questions.all),
    }),
    [queryClient],
  )
}

export function contentErrorMessage(error: unknown): string {
  if (error instanceof AqbClientError && error.code === 50302) {
    return '维护模式中：恢复待重启或正在执行，写操作已暂停。'
  }
  if (error instanceof Error && error.message.trim() !== '') {
    return error.message
  }
  if (typeof error === 'string' && error.trim() !== '') {
    return error
  }
  return '操作失败，请稍后重试'
}
