export const learningKeys = {
  all: ['learning'] as const,
  practice: {
    all: ['learning', 'practice'] as const,
    list: (filter?: unknown) => ['learning', 'practice', 'list', filter ?? {}] as const,
    detail: (id: string) => ['learning', 'practice', 'detail', id] as const,
  },
  grading: {
    all: ['learning', 'grading'] as const,
    list: (filter?: unknown) => ['learning', 'grading', 'list', filter ?? {}] as const,
    detail: (id: string) => ['learning', 'grading', 'detail', id] as const,
  },
  mistakes: {
    all: ['learning', 'mistakes'] as const,
    list: (filter?: unknown) => ['learning', 'mistakes', 'list', filter ?? {}] as const,
  },
  favorites: {
    all: ['learning', 'favorites'] as const,
    list: (filter?: unknown) => ['learning', 'favorites', 'list', filter ?? {}] as const,
  },
  reviews: {
    all: ['learning', 'reviews'] as const,
    list: (filter?: unknown) => ['learning', 'reviews', 'list', filter ?? {}] as const,
    summary: ['learning', 'reviews', 'summary'] as const,
    detail: (id: string) => ['learning', 'reviews', 'detail', id] as const,
    events: (filter?: unknown) => ['learning', 'reviews', 'events', filter ?? {}] as const,
  },
  exams: {
    all: ['learning', 'exams'] as const,
    list: (filter?: unknown) => ['learning', 'exams', 'list', filter ?? {}] as const,
    detail: (id: string) => ['learning', 'exams', 'detail', id] as const,
    attempts: (filter?: unknown) => ['learning', 'exams', 'attempts', filter ?? {}] as const,
    attempt: (id: string) => ['learning', 'exams', 'attempt', id] as const,
  },
  statistics: {
    all: ['learning', 'statistics'] as const,
    overview: (query?: unknown) => ['learning', 'statistics', 'overview', query ?? {}] as const,
    trends: (query?: unknown) => ['learning', 'statistics', 'trends', query ?? {}] as const,
    knowledgePoints: (query?: unknown) =>
      ['learning', 'statistics', 'knowledge-points', query ?? {}] as const,
    mistakes: (query?: unknown) => ['learning', 'statistics', 'mistakes', query ?? {}] as const,
  },
  settings: {
    all: ['learning', 'settings'] as const,
    detail: ['learning', 'settings', 'learning'] as const,
  },
}
