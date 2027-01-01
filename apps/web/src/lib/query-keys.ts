import type { QueryClient } from '@tanstack/react-query'
import type {
  BankStatus,
  CategoryFilter,
  KnowledgePointFilter,
  QuestionFilter,
} from './contracts/content'
import type { AiUsageFilter, GenerationFilter } from './contracts/ai'
import type { DocumentFilter } from './contracts/documents'
import type { JobFilter } from './contracts/jobs'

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
    reviews: (id: string) => ['questions', 'detail', id, 'reviews'] as const,
  },
  documents: {
    all: ['documents'] as const,
    list: (filter?: DocumentFilter) =>
      ['documents', 'list', filter ?? {}] as const,
    detail: (id: string) => ['documents', 'detail', id] as const,
    pages: (id: string, page: number, pageSize: number) =>
      ['documents', 'detail', id, 'pages', page, pageSize] as const,
    page: (id: string, pageNo: number) =>
      ['documents', 'detail', id, 'page', pageNo] as const,
    capabilities: () => ['documents', 'capabilities'] as const,
  },
  jobs: {
    all: ['jobs'] as const,
    list: (filter?: JobFilter) => ['jobs', 'list', filter ?? {}] as const,
    detail: (id: string) => ['jobs', 'detail', id] as const,
    logsAll: (id: string) => ['jobs', 'detail', id, 'logs'] as const,
    logs: (id: string, page: number, pageSize: number) =>
      ['jobs', 'detail', id, 'logs', page, pageSize] as const,
  },
  ai: {
    providers: {
      all: ['ai', 'providers'] as const,
      list: () => ['ai', 'providers', 'list'] as const,
      detail: (id: string) => ['ai', 'providers', 'detail', id] as const,
    },
    models: {
      all: ['ai', 'models'] as const,
      list: (providerId?: string | null) =>
        ['ai', 'models', 'list', providerId ?? null] as const,
      detail: (id: string) => ['ai', 'models', 'detail', id] as const,
    },
    bindings: {
      all: ['ai', 'bindings'] as const,
      current: () => ['ai', 'bindings', 'current'] as const,
    },
    usage: {
      all: ['ai', 'usage'] as const,
      list: (filter?: AiUsageFilter) =>
        ['ai', 'usage', 'list', filter ?? {}] as const,
    },
    generations: {
      all: ['ai', 'generations'] as const,
      list: (filter?: GenerationFilter) =>
        ['ai', 'generations', 'list', filter ?? {}] as const,
      detail: (id: string) => ['ai', 'generations', 'detail', id] as const,
    },
  },
}

export function invalidatePrefix(
  queryClient: QueryClient,
  prefix: readonly unknown[],
): Promise<void> {
  return queryClient.invalidateQueries({ queryKey: prefix })
}
