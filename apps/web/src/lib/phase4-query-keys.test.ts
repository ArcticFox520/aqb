import { QueryClient } from '@tanstack/react-query'
import { describe, expect, it } from 'vitest'
import { invalidatePrefix, queryKeys } from './query-keys'

describe('phase 4 query keys', () => {
  it('keeps exact document, job and AI key shapes', () => {
    expect(queryKeys.documents.all).toEqual(['documents'])
    expect(queryKeys.documents.list()).toEqual(['documents', 'list', {}])
    expect(queryKeys.documents.list({ bank_id: 'bank-1' })).toEqual([
      'documents',
      'list',
      { bank_id: 'bank-1' },
    ])
    expect(queryKeys.documents.detail('document-1')).toEqual([
      'documents',
      'detail',
      'document-1',
    ])
    expect(queryKeys.documents.pages('document-1', 2, 10)).toEqual([
      'documents',
      'detail',
      'document-1',
      'pages',
      2,
      10,
    ])
    expect(queryKeys.documents.page('document-1', 3)).toEqual([
      'documents',
      'detail',
      'document-1',
      'page',
      3,
    ])
    expect(queryKeys.documents.capabilities()).toEqual([
      'documents',
      'capabilities',
    ])

    expect(queryKeys.jobs.all).toEqual(['jobs'])
    expect(queryKeys.jobs.list({ kind: 'document_parse' })).toEqual([
      'jobs',
      'list',
      { kind: 'document_parse' },
    ])
    expect(queryKeys.jobs.detail('job-1')).toEqual(['jobs', 'detail', 'job-1'])
    expect(queryKeys.jobs.logs('job-1', 2, 5)).toEqual([
      'jobs',
      'detail',
      'job-1',
      'logs',
      2,
      5,
    ])

    expect(queryKeys.ai.providers.all).toEqual(['ai', 'providers'])
    expect(queryKeys.ai.providers.list()).toEqual([
      'ai',
      'providers',
      'list',
    ])
    expect(queryKeys.ai.providers.detail('provider-1')).toEqual([
      'ai',
      'providers',
      'detail',
      'provider-1',
    ])
    expect(queryKeys.ai.models.all).toEqual(['ai', 'models'])
    expect(queryKeys.ai.models.list('provider-1')).toEqual([
      'ai',
      'models',
      'list',
      'provider-1',
    ])
    expect(queryKeys.ai.models.list()).toEqual(['ai', 'models', 'list', null])
    expect(queryKeys.ai.models.detail('model-1')).toEqual([
      'ai',
      'models',
      'detail',
      'model-1',
    ])
    expect(queryKeys.ai.bindings.all).toEqual(['ai', 'bindings'])
    expect(queryKeys.ai.bindings.current()).toEqual([
      'ai',
      'bindings',
      'current',
    ])
    expect(queryKeys.ai.usage.list({ provider_id: 'provider-1' })).toEqual([
      'ai',
      'usage',
      'list',
      { provider_id: 'provider-1' },
    ])
    expect(queryKeys.ai.generations.all).toEqual(['ai', 'generations'])
    expect(queryKeys.ai.generations.list({ status: 'pending' })).toEqual([
      'ai',
      'generations',
      'list',
      { status: 'pending' },
    ])
    expect(queryKeys.ai.generations.detail('generation-1')).toEqual([
      'ai',
      'generations',
      'detail',
      'generation-1',
    ])
    expect(queryKeys.questions.reviews('question-1')).toEqual([
      'questions',
      'detail',
      'question-1',
      'reviews',
    ])
  })

  it('invalidates every cache under a resource prefix', async () => {
    const cases: Array<{
      prefix: readonly unknown[]
      keys: readonly (readonly unknown[])[]
    }> = [
      {
        prefix: queryKeys.documents.all,
        keys: [
          queryKeys.documents.list(),
          queryKeys.documents.detail('document-1'),
          queryKeys.documents.pages('document-1', 1, 20),
          queryKeys.documents.page('document-1', 2),
          queryKeys.documents.capabilities(),
        ],
      },
      {
        prefix: queryKeys.jobs.all,
        keys: [
          queryKeys.jobs.list(),
          queryKeys.jobs.detail('job-1'),
          queryKeys.jobs.logs('job-1', 1, 20),
        ],
      },
      {
        prefix: queryKeys.ai.providers.all,
        keys: [
          queryKeys.ai.providers.list(),
          queryKeys.ai.providers.detail('provider-1'),
        ],
      },
      {
        prefix: queryKeys.ai.models.all,
        keys: [
          queryKeys.ai.models.list('provider-1'),
          queryKeys.ai.models.detail('model-1'),
        ],
      },
      {
        prefix: queryKeys.ai.bindings.all,
        keys: [queryKeys.ai.bindings.current()],
      },
      {
        prefix: queryKeys.ai.usage.all,
        keys: [queryKeys.ai.usage.list()],
      },
      {
        prefix: queryKeys.ai.generations.all,
        keys: [
          queryKeys.ai.generations.list(),
          queryKeys.ai.generations.detail('generation-1'),
        ],
      },
      {
        prefix: queryKeys.questions.all,
        keys: [
          queryKeys.questions.list(),
          queryKeys.questions.detail('question-1'),
          queryKeys.questions.reviews('question-1'),
        ],
      },
    ]

    for (const testCase of cases) {
      const queryClient = new QueryClient()
      for (const key of testCase.keys) {
        queryClient.setQueryData(key, { seeded: true })
      }
      await invalidatePrefix(queryClient, testCase.prefix)
      for (const key of testCase.keys) {
        expect(
          queryClient.getQueryState(key)?.isInvalidated,
          `expected invalidation for ${JSON.stringify(key)}`,
        ).toBe(true)
      }
    }
  })
})
