import { beforeEach, describe, expect, it, vi } from 'vitest'

const invokeMock = vi.hoisted(() => vi.fn())

vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }))

import { TauriAqbClient } from './tauri-client'

describe('TauriAqbClient phase 5 command mapping', () => {
  beforeEach(() => {
    invokeMock.mockReset()
  })

  it('maps practice submit with idempotency key', async () => {
    invokeMock.mockResolvedValue({ submitted: [], summary: {} })
    await new TauriAqbClient().practice.submit(
      'session-1',
      { question_ids: [] },
      'key-1',
    )
    expect(invokeMock).toHaveBeenCalledWith('practice_submit', {
      id: 'session-1',
      request: { question_ids: [] },
      idempotency_key: 'key-1',
    })
  })

  it('maps attachment content and exam start attempt', async () => {
    invokeMock.mockResolvedValue({ mime_type: 'image/png', content_base64: '' })
    await new TauriAqbClient().practice.attachmentContent('a1', 'processed')
    expect(invokeMock).toHaveBeenCalledWith('learning_attachment_content', {
      attachment_id: 'a1',
      variant: 'processed',
    })
    invokeMock.mockResolvedValue({ attempt: {}, session: {}, created: true })
    await new TauriAqbClient().exams.startAttempt('e1', { shuffle_questions: true }, 'k2')
    expect(invokeMock).toHaveBeenCalledWith('exam_start_attempt', {
      id: 'e1',
      request: { shuffle_questions: true },
      idempotency_key: 'k2',
    })
    await new TauriAqbClient().reviews.events('r1')
    expect(invokeMock).toHaveBeenCalledWith('review_events', { id: 'r1' })
  })
})
