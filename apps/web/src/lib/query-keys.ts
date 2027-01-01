import type { QueryClient } from '@tanstack/react-query'
import type {
  BankStatus,
  CategoryFilter,
  KnowledgePointFilter,
  QuestionFilter,
} from './contracts/content'

export const queryKeys = {
  banks: {
    all: ['banks'] as const,
    list: (status?: BankStatus) => ['banks', 'list', status ?? null] as const,
    detail: (id: string) => ['banks', 'detail', id] as const,
  },
  categories: {
    all: ['categories'] as const,
    list: (filter?: CategoryFilter) =>
      ['categories', 'list', filter ?? {}] as const,
    detail: (id: string) => ['categories', 'detail', id] as const,
  },
  knowledgePoints: {
    all: ['knowledge-points'] as const,
    list: (filter?: KnowledgePointFilter) =>
      ['knowledge-points', 'list', filter ?? {}] as const,
    detail: (id: string) => ['knowledge-points', 'detail', id] as const,
  },
  tags: {
    all: ['tags'] as const,
    list: () => ['tags', 'list'] as const,
    detail: (id: string) => ['tags', 'detail', id] as const,
  },
  questions: {
    all: ['questions'] as const,
    list: (filter?: QuestionFilter) =>
      ['questions', 'list', filter ?? {}] as const,
    detail: (id: string) => ['questions', 'detail', id] as const,
    versions: (id: string) => ['questions', 'detail', id, 'versions'] as const,
  },
}

export function invalidatePrefix(
  queryClient: QueryClient,
  prefix: readonly unknown[],
): Promise<void> {
  return queryClient.invalidateQueries({ queryKey: prefix })
}
