import { describe, expect, it, vi } from 'vitest'
import {
  makeMockClient,
  mockAiProvider,
  mockDocument,
  mockJob,
  mockJobLog,
} from './mock-client'

describe('makeMockClient phase 4 defaults', () => {
  it('implements documents, jobs, AI and review methods', async () => {
    const client = makeMockClient()

    await expect(client.documents.list()).resolves.toMatchObject({
      items: [],
      total: 0,
    })
    await expect(client.documents.get('document-1')).resolves.toMatchObject({
      id: 'document-1',
    })
    await expect(client.documents.capabilities()).resolves.toHaveProperty(
      'limits.max_pages',
    )
    await expect(
      client.documents.parse('document-1'),
    ).resolves.toMatchObject({ job_id: 'job-1' })
    await expect(client.jobs.cancel('job-1')).resolves.toMatchObject({
      status: 'cancelled',
    })
    await expect(client.jobs.logs('job-1')).resolves.toMatchObject({
      items: [],
      total: 0,
    })
    await expect(client.ai.providers.list()).resolves.toEqual([])
    await expect(
      client.ai.bindings.set({ question_generation: 'model-1' }),
    ).resolves.toHaveProperty('bindings')
    await expect(client.ai.usage.list()).resolves.toMatchObject({
      items: [],
      total: 0,
    })
    await expect(
      client.ai.generations.get('generation-1'),
    ).resolves.toHaveProperty('job')
    await expect(
      client.ai.generations.confirm('generation-1'),
    ).resolves.toHaveProperty('counts')
    await expect(client.questions.reviews('question-1')).resolves.toEqual([])
  })

  it('supports nested resource overrides and mock builders', async () => {
    const provider = mockAiProvider({ id: 'provider-x' })
    const list = vi.fn(async () => [provider])
    const client = makeMockClient({ ai: { providers: { list } } })

    await expect(client.ai.providers.list()).resolves.toEqual([provider])
    expect(list).toHaveBeenCalledTimes(1)
    expect(mockDocument({ title: 'Custom' }).title).toBe('Custom')
    expect(mockJob({ progress: 42 }).progress).toBe(42)
    expect(mockJobLog({ message: 'Custom log' }).message).toBe('Custom log')
  })
})
