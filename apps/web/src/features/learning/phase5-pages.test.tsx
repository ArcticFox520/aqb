import { fireEvent, screen, waitFor } from '@testing-library/react'
import { Route, Routes } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'
import { renderWithClient } from '@/test/render'
import { makeMockClient } from '@/test/mock-client'
import { PracticePage } from '@/features/practice/practice-page'
import { PracticeSessionPage } from '@/features/practice/practice-session-page'
import { GradingDetailPage } from '@/features/grading/grading-detail-page'
import { LearningSettingsCard } from '@/features/learning/learning-settings-card'

const emptyPage = { items: [], total: 0, page: 1, page_size: 20 }

describe('Phase 5 pages', () => {
  it('previews a practice selection', async () => {
    const preview = vi.fn(async () => ({
      valid: true,
      mode: 'sequential',
      available: 2,
      requested: 10,
      selected_count: 2,
      missing_question_ids: [],
      shortage: false,
      random_seed: null,
      questions: [],
    }))
    const client = makeMockClient({
      practice: { preview: preview as never, listSessions: vi.fn(async () => emptyPage) as never },
    })
    renderWithClient(<PracticePage />, client)
    fireEvent.click(screen.getByRole('button', { name: '预览' }))
    await waitFor(() => expect(preview).toHaveBeenCalled())
    expect(await screen.findByText(/可用 2/)).toBeInTheDocument()
  })

  it('saves an objective answer in the session runner', async () => {
    const session = {
      id: 's1',
      session_type: 'practice',
      mode: 'custom',
      title: 'Session',
      bank_id: 'bank-1',
      exam_id: null,
      status: 'in_progress',
      question_count: 1,
      current_index: 0,
      started_at: 0,
      last_activity_at: 0,
      paused_at: null,
      finished_at: null,
      active_duration_ms: 0,
      active_since: 0,
      created_at: 0,
      updated_at: 0,
      summary: {
        question_count: 1,
        submitted_count: 0,
        confirmed_count: 0,
        pending_count: 0,
        failed_count: 0,
        attempt_count: 0,
        confirmed_score: 0,
        confirmed_max_score: 0,
      },
      questions: [
        {
          index: 0,
          question_id: 'q1',
          question_version_id: 'q1-v1',
          version_no: 1,
          score: 5,
          question_type: 'single_choice',
          stem: '题目一',
          options: [
            { key: 'A', text: 'A' },
            { key: 'B', text: 'B' },
          ],
          difficulty: 'medium',
          user: null,
          reveal: null,
        },
      ],
    }
    const saveAnswer = vi.fn(async () => session)
    const client = makeMockClient({
      practice: {
        getSession: vi.fn(async () => session) as never,
        saveAnswer: saveAnswer as never,
      },
    })
    renderWithClient(
      <Routes>
        <Route path="/practice/sessions/:id" element={<PracticeSessionPage />} />
      </Routes>,
      client,
      { initialEntries: ['/practice/sessions/s1'] },
    )
    const input = await screen.findByLabelText(/答案/)
    fireEvent.change(input, { target: { value: 'A' } })
    fireEvent.click(screen.getByRole('button', { name: '保存草稿' }))
    await waitFor(() =>
      expect(saveAnswer).toHaveBeenCalledWith('s1', {
        question_id: 'q1',
        answer_mode: 'text',
        answer_text: null,
        answer_json: 'A',
        time_spent_ms: null,
      }),
    )
  })

  it('confirms a pending grading suggestion', async () => {
    const detail = {
      id: 'g1',
      answer_id: 'a1',
      question_id: 'q1',
      question_version_id: 'q1-v1',
      session_id: 's1',
      session_type: 'practice',
      exam_id: null,
      attempt_no: 1,
      is_current: true,
      method: 'ai',
      status: 'pending_confirmation',
      raw_score: 4,
      final_score: null,
      max_score: 5,
      scoring_points: null,
      reason: 'reason',
      loss_reason: null,
      reference_answer: null,
      suggestions: null,
      confidence: 0.8,
      provider_id: null,
      model_id: null,
      provider_name: null,
      model_name: null,
      job_id: null,
      decision_version: 0,
      confirmed_at: null,
      rejected_at: null,
      reject_reason: null,
      failure_code: null,
      failure_message: null,
      created_at: 0,
      updated_at: 0,
      answer: {
        id: 'a1',
        question_id: 'q1',
        question_version_id: 'q1-v1',
        attempt_no: 1,
        submission_status: 'submitted',
        grading_status: 'pending_confirmation',
        answer_mode: 'text',
        answer_text: 'answer',
        answer_json: null,
        recognition_status: 'none',
        recognized_text: null,
        recognition_job_id: null,
        grading_job_id: null,
        is_latest: true,
        time_spent_ms: null,
        submitted_at: 0,
        created_at: 0,
        updated_at: 0,
        attachments: [],
      },
      question: {
        snapshot_version: 1,
        bank_id: 'bank-1',
        category_id: null,
        type: 'short_answer',
        stem: '题目',
        options: [],
        answer_json: null,
        reference_answer: null,
        explanation: null,
        difficulty: 'medium',
        default_score: 5,
        scoring_rubric: [],
        knowledge_points: [],
        tags: [],
        source: { document_id: null, page_numbers: [], snapshot: null, excerpt: null },
      },
      attachments: [],
      adjustments: [],
    }
    const confirm = vi.fn(async () => ({ status: 'confirmed' }))
    const client = makeMockClient({
      grading: { get: vi.fn(async () => detail) as never, confirm: confirm as never },
    })
    renderWithClient(
      <Routes>
        <Route path="/grading/:id" element={<GradingDetailPage />} />
      </Routes>,
      client,
      { initialEntries: ['/grading/g1'] },
    )
    fireEvent.click(await screen.findByRole('button', { name: '确认' }))
    await waitFor(() => expect(confirm).toHaveBeenCalledWith('g1', expect.any(String)))
  })

  it('saves learning settings', async () => {
    const update = vi.fn(async () => {
      throw new Error('should not be called')
    })
    const client = makeMockClient({
      settings: { update: update as never },
    })
    renderWithClient(<LearningSettingsCard />, client)
    const timezone = await screen.findByLabelText('统计时区')
    fireEvent.change(timezone, { target: { value: 'UTC' } })
    fireEvent.click(screen.getByRole('button', { name: '保存学习设置' }))
    await waitFor(() =>
      expect(update).toHaveBeenCalledWith(expect.objectContaining({ stats_timezone: 'UTC' })),
    )
  })
})

const baseSession = {
  id: 's1',
  session_type: 'practice',
  mode: 'custom',
  title: 'Session',
  bank_id: 'bank-1',
  exam_id: null,
  status: 'in_progress',
  question_count: 1,
  current_index: 0,
  started_at: 0,
  last_activity_at: 0,
  paused_at: null,
  finished_at: null,
  active_duration_ms: 0,
  active_since: 0,
  created_at: 0,
  updated_at: 0,
  summary: {
    question_count: 1,
    submitted_count: 0,
    confirmed_count: 0,
    pending_count: 0,
    failed_count: 0,
    attempt_count: 0,
    confirmed_score: 0,
    confirmed_max_score: 0,
  },
  questions: [
    {
      index: 0,
      question_id: 'q1',
      question_version_id: 'q1-v1',
      version_no: 1,
      score: 5,
      question_type: 'short_answer',
      stem: '题目一',
      options: [],
      difficulty: 'medium',
      user: null,
      reveal: null,
    },
  ],
}

it('sends required practice filters and reuses the preview random seed', async () => {
  const preview = vi.fn(async (request: { mode: string; random_seed?: number | null }) => ({
    valid: true,
    mode: request.mode,
    available: 2,
    requested: 10,
    selected_count: 2,
    missing_question_ids: [],
    shortage: false,
    random_seed: request.mode === 'random' ? 42 : null,
    questions: [],
  }))
  const create = vi.fn(async () => ({ created: true, session: { id: 's1' } }))
  const client = makeMockClient({
    practice: {
      preview: preview as never,
      create: create as never,
      listSessions: vi.fn(async () => emptyPage) as never,
    },
  })
  renderWithClient(<PracticePage />, client)
  fireEvent.change(screen.getByLabelText('模式'), {
    target: { value: 'knowledge' },
  })
  fireEvent.change(screen.getByLabelText('分类 ID（逗号分隔）'), {
    target: { value: 'cat-1' },
  })
  fireEvent.change(screen.getByLabelText('知识点 ID（逗号分隔）'), {
    target: { value: 'kp-1,kp-2' },
  })
  fireEvent.change(screen.getByLabelText('题型（逗号分隔）'), {
    target: { value: 'single_choice' },
  })
  fireEvent.change(screen.getByLabelText('难度（逗号分隔）'), {
    target: { value: 'medium' },
  })
  fireEvent.click(screen.getByRole('button', { name: '预览' }))
  await waitFor(() =>
    expect(preview).toHaveBeenCalledWith(
      expect.objectContaining({
        mode: 'knowledge',
        category_ids: ['cat-1'],
        knowledge_point_ids: ['kp-1', 'kp-2'],
        types: ['single_choice'],
        difficulties: ['medium'],
      }),
    ),
  )
  fireEvent.change(screen.getByLabelText('模式'), {
    target: { value: 'random' },
  })
  fireEvent.click(screen.getByRole('button', { name: '预览' }))
  await waitFor(() => expect(preview).toHaveBeenCalledTimes(2))
  await screen.findByText(/可用 2/)
  expect(screen.getByLabelText('随机种子（可选）')).toHaveValue('42')
  fireEvent.click(screen.getByRole('button', { name: '创建并开始' }))
  await waitFor(() =>
    expect(create).toHaveBeenCalledWith(
      expect.objectContaining({ mode: 'random', random_seed: 42 }),
      expect.any(String),
    ),
  )
})

it('uses a fresh idempotency key for each submit action', async () => {
  const submit = vi.fn(async (...args: [string, unknown, string?]) => {
    void args
    return { submitted: [], summary: baseSession.summary }
  })
  const client = makeMockClient({
    practice: {
      getSession: vi.fn(async () => baseSession) as never,
      submit: submit as never,
    },
  })
  renderWithClient(
    <Routes>
      <Route path="/practice/sessions/:id" element={<PracticeSessionPage />} />
    </Routes>,
    client,
    { initialEntries: ['/practice/sessions/s1'] },
  )
  fireEvent.click(await screen.findByRole('button', { name: '提交' }))
  await waitFor(() => expect(submit).toHaveBeenCalledTimes(1))
  fireEvent.click(screen.getByRole('button', { name: '提交' }))
  await waitFor(() => expect(submit).toHaveBeenCalledTimes(2))
  const firstKey = submit.mock.calls[0][2]
  const secondKey = submit.mock.calls[1][2]
  expect(firstKey).toBeTruthy()
  expect(secondKey).toBeTruthy()
  expect(firstKey).not.toBe(secondKey)
})

it('saves an image-only draft before uploading the first attachment', async () => {
  const saved = {
    ...baseSession,
    questions: [
      {
        ...baseSession.questions[0],
        user: {
          id: 'a1',
          question_id: 'q1',
          question_version_id: 'q1-v1',
          attempt_no: 1,
          submission_status: 'draft',
          grading_status: 'ungraded',
          answer_mode: 'image',
          answer_text: null,
          answer_json: null,
          recognition_status: 'none',
          recognized_text: null,
          recognition_job_id: null,
          grading_job_id: null,
          is_latest: true,
          time_spent_ms: null,
          submitted_at: null,
          created_at: 0,
          updated_at: 0,
          attachments: [],
        },
      },
    ],
  }
  const saveAnswer = vi.fn(async () => saved)
  const uploadAttachments = vi.fn(async () => ({
    answer_id: 'a1',
    attachments: [],
  }))
  const client = makeMockClient({
    practice: {
      getSession: vi.fn(async () => baseSession) as never,
      saveAnswer: saveAnswer as never,
      uploadAttachments: uploadAttachments as never,
    },
  })
  renderWithClient(
    <Routes>
      <Route path="/practice/sessions/:id" element={<PracticeSessionPage />} />
    </Routes>,
    client,
    { initialEntries: ['/practice/sessions/s1'] },
  )
  const input = await screen.findByLabelText('上传图片')
  const file = new File(['png-bytes'], 'shot.png', { type: 'image/png' })
  fireEvent.change(input, { target: { files: [file] } })
  await waitFor(() =>
    expect(saveAnswer).toHaveBeenCalledWith(
      's1',
      expect.objectContaining({
        question_id: 'q1',
        answer_mode: 'image',
        answer_text: null,
        answer_json: null,
      }),
    ),
  )
  await waitFor(() =>
    expect(uploadAttachments).toHaveBeenCalledWith(
      'a1',
      expect.objectContaining({
        attachments: [expect.objectContaining({ filename: 'shot.png' })],
      }),
    ),
  )
})

it('renders uploaded answer images from the processed attachment content', async () => {
  const attachment = {
    id: 'att-1',
    answer_id: 'a1',
    sort_order: 0,
    original_filename: 'shot.png',
    mime_type: 'image/png',
    size_bytes: 4,
    width: 10,
    height: 10,
    rotation_degrees: 0,
    crop: null,
    compress: null,
    recognition_status: 'recognized',
    ocr_text: '42',
    ocr_confidence: 0.9,
    recognition_source: 'ocr',
    recognition_job_id: null,
    has_processed: true,
    created_at: 0,
    updated_at: 0,
  }
  const session = {
    ...baseSession,
    questions: [
      {
        ...baseSession.questions[0],
        user: {
          id: 'a1',
          question_id: 'q1',
          question_version_id: 'q1-v1',
          attempt_no: 1,
          submission_status: 'draft',
          grading_status: 'ungraded',
          answer_mode: 'image',
          answer_text: null,
          answer_json: null,
          recognition_status: 'recognized',
          recognized_text: '42',
          recognition_job_id: null,
          grading_job_id: null,
          is_latest: true,
          time_spent_ms: null,
          submitted_at: null,
          created_at: 0,
          updated_at: 0,
          attachments: [attachment],
        },
      },
    ],
  }
  const attachmentContent = vi.fn(async () => ({
    mime_type: 'image/png',
    content_base64: 'aGVsbG8=',
  }))
  const client = makeMockClient({
    practice: {
      getSession: vi.fn(async () => session) as never,
      attachmentContent: attachmentContent as never,
    },
  })
  renderWithClient(
    <Routes>
      <Route path="/practice/sessions/:id" element={<PracticeSessionPage />} />
    </Routes>,
    client,
    { initialEntries: ['/practice/sessions/s1'] },
  )
  const image = await screen.findByAltText('shot.png')
  expect(image).toHaveAttribute('src', 'data:image/png;base64,aGVsbG8=')
  expect(attachmentContent).toHaveBeenCalledWith('att-1', 'processed')
})
