import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { ArrowLeft, Paperclip, RotateCw, Trash2, Upload } from 'lucide-react'
import { useRef, useState } from 'react'
import { Link, useParams } from 'react-router-dom'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Checkbox } from '@/components/ui/checkbox'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Skeleton } from '@/components/ui/skeleton'
import { Textarea } from '@/components/ui/textarea'
import { useAqbClient } from '@/lib/client-context'
import { learningKeys } from '@/features/learning/query-keys'
import {
  errorMessage,
  formatDateTime,
  newIdempotencyKey,
  readFileAsBase64,
} from '@/features/learning/shared'
import type { PracticeSessionQuestion } from '@/lib/contracts/learning'

function isObjective(type: string) {
  return !['short_answer', 'calculation', 'comprehensive'].includes(type)
}

function AttachmentImage({
  attachmentId,
  filename,
}: {
  attachmentId: string
  filename: string
}) {
  const client = useAqbClient()
  const query = useQuery({
    queryKey: ['learning', 'attachment-content', attachmentId],
    queryFn: () => client.practice.attachmentContent(attachmentId, 'processed'),
    staleTime: 60_000,
  })
  if (query.isPending) {
    return <Skeleton className="h-24 w-40" />
  }
  if (query.isError) {
    return (
      <span className="text-xs text-muted-foreground">图片无法加载：{filename}</span>
    )
  }
  return (
    <img
      src={`data:${query.data.mime_type};base64,${query.data.content_base64}`}
      alt={filename}
      className="max-h-48 max-w-full rounded border object-contain"
    />
  )
}

function QuestionCard({
  sessionId,
  question,
  editable,
}: {
  sessionId: string
  question: PracticeSessionQuestion
  editable: boolean
}) {
  const client = useAqbClient()
  const queryClient = useQueryClient()
  const answer = question.user
  const [text, setText] = useState(
    answer?.answer_text ??
      (isObjective(question.question_type)
        ? answer?.answer_json === null || answer?.answer_json === undefined
          ? ''
          : Array.isArray(answer.answer_json)
            ? (answer.answer_json as unknown[]).join(',')
            : typeof answer.answer_json === 'boolean'
              ? String(answer.answer_json)
              : String(answer.answer_json)
        : ''),
  )
  const [recognitionText, setRecognitionText] = useState(
    answer?.recognized_text ?? answer?.answer_text ?? '',
  )
  const [error, setError] = useState<string | null>(null)

  function invalidate() {
    void queryClient.invalidateQueries({
      queryKey: learningKeys.practice.detail(sessionId),
    })
    void queryClient.invalidateQueries({
      queryKey: ['learning', 'attachment-content'],
    })
  }

  const saveMutation = useMutation({
    mutationFn: () => {
      const hasAttachments = (answer?.attachments.length ?? 0) > 0
      if (isObjective(question.question_type)) {
        let value: unknown = text.trim()
        if (question.question_type === 'true_false') {
          value = text.trim().toLowerCase() === 'true'
        } else if (
          question.question_type === 'multiple_choice' ||
          question.question_type === 'fill_blank'
        ) {
          value = text
            .split(',')
            .map((item) => item.trim())
            .filter((item) => item !== '')
        }
        return client.practice.saveAnswer(sessionId, {
          question_id: question.question_id,
          answer_mode: hasAttachments ? 'mixed' : 'text',
          answer_text: null,
          answer_json: value,
          time_spent_ms: null,
        })
      }
      const trimmed = text.trim()
      const answerMode = hasAttachments
        ? trimmed === ''
          ? 'image'
          : 'mixed'
        : trimmed === ''
          ? 'image'
          : 'text'
      return client.practice.saveAnswer(sessionId, {
        question_id: question.question_id,
        answer_mode: answerMode,
        answer_text: trimmed === '' ? null : text,
        answer_json: null,
        time_spent_ms: null,
      })
    },
    onSuccess: () => {
      setError(null)
      invalidate()
    },
    onError: (value) => setError(errorMessage(value)),
  })

  const uploadMutation = useMutation({
    mutationFn: async (files: FileList) => {
      let target = answer
      if (!target) {
        const saved = await client.practice.saveAnswer(sessionId, {
          question_id: question.question_id,
          answer_mode: 'image',
          answer_text: null,
          answer_json: null,
          time_spent_ms: null,
        })
        target =
          saved.questions.find((item) => item.question_id === question.question_id)
            ?.user ?? null
      }
      if (!target) throw new Error('保存图片草稿失败')
      const attachments = []
      for (const file of Array.from(files)) {
        attachments.push({
          filename: file.name,
          content_base64: await readFileAsBase64(file),
        })
      }
      return client.practice.uploadAttachments(target.id, { attachments })
    },
    onSuccess: () => invalidate(),
    onError: (value) => setError(errorMessage(value)),
  })

  const reorderMutation = useMutation({
    mutationFn: (attachmentIds: string[]) => {
      if (!answer) throw new Error('请先保存草稿')
      return client.practice.reorderAttachments(answer.id, {
        attachment_ids: attachmentIds,
      })
    },
    onSuccess: () => invalidate(),
    onError: (value) => setError(errorMessage(value)),
  })

  const rotateMutation = useMutation({
    mutationFn: (attachmentId: string) => {
      const attachment = answer?.attachments.find((item) => item.id === attachmentId)
      if (!answer || !attachment) throw new Error('附件不存在')
      return client.practice.processAttachment(answer.id, attachmentId, {
        rotation_degrees: (attachment.rotation_degrees + 90) % 360,
        crop: attachment.crop,
        compress: attachment.compress,
      })
    },
    onSuccess: () => invalidate(),
    onError: (value) => setError(errorMessage(value)),
  })

  const deleteMutation = useMutation({
    mutationFn: (attachmentId: string) => {
      if (!answer) throw new Error('附件不存在')
      return client.practice.deleteAttachment(answer.id, attachmentId)
    },
    onSuccess: () => invalidate(),
    onError: (value) => setError(errorMessage(value)),
  })

  const recognizeMutation = useMutation({
    mutationFn: () => {
      if (!answer) throw new Error('请先保存草稿')
      return client.practice.triggerRecognition(answer.id, { method: 'auto' })
    },
    onSuccess: () => invalidate(),
    onError: (value) => setError(errorMessage(value)),
  })

  const confirmMutation = useMutation({
    mutationFn: () => {
      if (!answer) throw new Error('请先保存草稿')
      return client.practice.confirmRecognition(answer.id, { text: recognitionText })
    },
    onSuccess: () => invalidate(),
    onError: (value) => setError(errorMessage(value)),
  })

  return (
    <Card>
      <CardHeader>
        <div className="flex flex-wrap items-center gap-2">
          <Badge variant="outline">第 {question.index + 1} 题</Badge>
          <Badge variant="outline">{question.question_type}</Badge>
          <Badge variant="outline">{question.score} 分</Badge>
          {answer && <Badge variant="outline">{answer.grading_status}</Badge>}
        </div>
        <CardTitle className="text-base leading-6">{question.stem}</CardTitle>
        {question.options.length > 0 && (
          <CardDescription>
            {question.options.map((option) => `${option.key}. ${option.text}`).join(' · ')}
          </CardDescription>
        )}
      </CardHeader>
      <CardContent className="space-y-3">
        {editable ? (
          <div className="space-y-2">
            <Label htmlFor={`answer-${question.question_id}`}>
              {isObjective(question.question_type)
                ? '答案（多选/填空用逗号分隔）'
                : '作答文本'}
            </Label>
            {isObjective(question.question_type) &&
            ['multiple_choice', 'fill_blank'].includes(question.question_type) ? (
              <Input
                id={`answer-${question.question_id}`}
                value={text}
                onChange={(event) => setText(event.target.value)}
              />
            ) : isObjective(question.question_type) ? (
              <Input
                id={`answer-${question.question_id}`}
                value={text}
                onChange={(event) => setText(event.target.value)}
                placeholder="单选填选项 key；判断填 true/false"
              />
            ) : (
              <Textarea
                id={`answer-${question.question_id}`}
                value={text}
                onChange={(event) => setText(event.target.value)}
                rows={4}
              />
            )}
            <div className="flex flex-wrap gap-2">
              <Button
                size="sm"
                disabled={saveMutation.isPending}
                onClick={() => saveMutation.mutate()}
              >
                保存草稿
              </Button>
            </div>
          </div>
        ) : (
          <div className="space-y-1 text-sm">
            <p className="whitespace-pre-wrap">{answer?.answer_text ?? '未作答'}</p>
            {answer?.answer_json !== null && answer?.answer_json !== undefined && (
              <p className="text-muted-foreground">
                结构化答案：{JSON.stringify(answer.answer_json)}
              </p>
            )}
          </div>
        )}

        {answer && answer.attachments.length > 0 && !editable && (
          <div className="space-y-2 rounded-md border p-3">
            <span className="text-sm font-medium">作答图片</span>
            <div className="flex flex-wrap gap-2">
              {answer.attachments.map((attachment) => (
                <AttachmentImage
                  key={attachment.id}
                  attachmentId={attachment.id}
                  filename={attachment.original_filename}
                />
              ))}
            </div>
          </div>
        )}

        {editable && (
          <div className="space-y-2 rounded-md border p-3">
            <div className="flex flex-wrap items-center gap-2">
              <Paperclip className="size-4" />
              <span className="text-sm font-medium">作答图片</span>
              <label className="inline-flex cursor-pointer items-center gap-1 rounded-md border px-2 py-1 text-xs">
                <Upload className="size-3" />
                上传图片
                <input
                  type="file"
                  aria-label="上传图片"
                  accept="image/png,image/jpeg,image/webp"
                  multiple
                  className="hidden"
                  onChange={(event) => {
                    if (event.target.files?.length) {
                      uploadMutation.mutate(event.target.files)
                      event.target.value = ''
                    }
                  }}
                />
              </label>
              <Button
                size="sm"
                variant="outline"
                disabled={
                  !answer ||
                  answer.attachments.length === 0 ||
                  recognizeMutation.isPending
                }
                onClick={() => recognizeMutation.mutate()}
              >
                识别
              </Button>
            </div>
            {answer?.attachments.map((attachment, index) => {
              const ids = answer.attachments.map((item) => item.id)
              const swap = (from: number, to: number) => {
                if (to < 0 || to >= ids.length) return
                const next = [...ids]
                ;[next[from], next[to]] = [next[to], next[from]]
                reorderMutation.mutate(next)
              }
              return (
                <div
                  key={attachment.id}
                  className="flex flex-wrap items-center gap-2 rounded border px-2 py-1 text-xs"
                >
                  <AttachmentImage
                    attachmentId={attachment.id}
                    filename={attachment.original_filename}
                  />
                  <span className="font-medium">{attachment.original_filename}</span>
                  <Badge variant="outline">{attachment.recognition_status}</Badge>
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={reorderMutation.isPending || index === 0}
                    onClick={() => swap(index, index - 1)}
                  >
                    上移
                  </Button>
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={
                      reorderMutation.isPending ||
                      index === answer.attachments.length - 1
                    }
                    onClick={() => swap(index, index + 1)}
                  >
                    下移
                  </Button>
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={rotateMutation.isPending}
                    onClick={() => rotateMutation.mutate(attachment.id)}
                  >
                    <RotateCw className="size-3" />
                    旋转
                  </Button>
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={deleteMutation.isPending}
                    onClick={() => deleteMutation.mutate(attachment.id)}
                  >
                    <Trash2 className="size-3" />
                    删除
                  </Button>
                </div>
              )
            })}
            {answer?.recognized_text && (
              <div className="space-y-1">
                <Label htmlFor={`recognition-${question.question_id}`}>
                  识别文本（确认后写入作答）
                </Label>
                <Textarea
                  id={`recognition-${question.question_id}`}
                  value={recognitionText}
                  onChange={(event) => setRecognitionText(event.target.value)}
                  rows={2}
                />
                <Button
                  size="sm"
                  variant="outline"
                  disabled={confirmMutation.isPending}
                  onClick={() => confirmMutation.mutate()}
                >
                  确认识别文本
                </Button>
              </div>
            )}
          </div>
        )}

        {error && (
          <p role="alert" className="text-sm text-destructive">
            {error}
          </p>
        )}

        {question.reveal && (
          <div className="space-y-1 rounded-md border border-dashed p-3 text-sm">
            <p className="font-medium">
              正确答案：{JSON.stringify(question.reveal.answer_json)}
            </p>
            {question.reveal.reference_answer && (
              <p className="text-muted-foreground">
                参考：{question.reveal.reference_answer}
              </p>
            )}
            {question.reveal.explanation && (
              <p className="text-muted-foreground">解析：{question.reveal.explanation}</p>
            )}
            <p>
              最终分：
              {question.reveal.final_score === null
                ? '待确认'
                : `${question.reveal.final_score} / ${question.reveal.max_score ?? question.score}`}
            </p>
          </div>
        )}
      </CardContent>
    </Card>
  )
}

export function PracticeSessionPage() {
  const client = useAqbClient()
  const queryClient = useQueryClient()
  const { id = '' } = useParams()
  const [autoSubmit, setAutoSubmit] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const submitKey = useRef<string | null>(null)
  const sessionQuery = useQuery({
    queryKey: learningKeys.practice.detail(id),
    queryFn: () => client.practice.getSession(id),
    enabled: id !== '',
    refetchInterval: (query) => {
      const data = query.state.data
      if (!data) return false
      const pending = data.questions.some((question) => {
        const status = question.user?.grading_status
        return (
          status === 'queued' ||
          status === 'grading' ||
          status === 'pending_confirmation' ||
          question.user?.recognition_status === 'pending'
        )
      })
      return pending ? 4000 : false
    },
  })

  function invalidate() {
    void queryClient.invalidateQueries({ queryKey: learningKeys.practice.detail(id) })
  }

  const submitMutation = useMutation({
    mutationFn: () => {
      if (!submitKey.current) submitKey.current = newIdempotencyKey()
      return client.practice.submit(id, { question_ids: [] }, submitKey.current)
    },
    onSuccess: () => {
      submitKey.current = null
      setError(null)
      invalidate()
    },
    onError: (value) => setError(errorMessage(value)),
  })
  const pauseMutation = useMutation({
    mutationFn: () => client.practice.pause(id),
    onSuccess: invalidate,
    onError: (value) => setError(errorMessage(value)),
  })
  const resumeMutation = useMutation({
    mutationFn: () => client.practice.resume(id),
    onSuccess: invalidate,
    onError: (value) => setError(errorMessage(value)),
  })
  const finishMutation = useMutation({
    mutationFn: () => client.practice.finish(id, { auto_submit: autoSubmit }),
    onSuccess: invalidate,
    onError: (value) => setError(errorMessage(value)),
  })

  if (sessionQuery.isPending) {
    return <Skeleton className="mx-auto h-40 w-full max-w-5xl" />
  }
  if (sessionQuery.isError) {
    return (
      <p role="alert" className="mx-auto max-w-5xl text-sm text-destructive">
        无法加载会话：{errorMessage(sessionQuery.error)}
      </p>
    )
  }
  const session = sessionQuery.data
  const editable =
    session.status === 'in_progress' || session.status === 'paused'
  const isExam = session.session_type === 'exam'

  return (
    <div className="mx-auto flex max-w-5xl flex-col gap-4">
      <header className="flex flex-wrap items-start justify-between gap-3">
        <div className="space-y-1">
          <Link
            to={isExam && session.exam_id ? `/exams` : '/practice'}
            className="inline-flex items-center gap-1 text-sm text-muted-foreground hover:underline"
          >
            <ArrowLeft className="size-3" />
            {isExam ? '返回考试' : '返回练习'}
          </Link>
          <h1 className="text-2xl font-semibold tracking-tight">
            {session.title || (isExam ? '考试作答' : '练习会话')}
          </h1>
          <p className="text-sm text-muted-foreground">
            {session.session_type} · {session.mode} · {session.status} · 开始于{' '}
            {formatDateTime(session.started_at)}
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {!isExam && editable && session.status === 'in_progress' && (
            <Button
              size="sm"
              variant="outline"
              disabled={pauseMutation.isPending}
              onClick={() => pauseMutation.mutate()}
            >
              暂停
            </Button>
          )}
          {!isExam && editable && session.status === 'paused' && (
            <Button
              size="sm"
              variant="outline"
              disabled={resumeMutation.isPending}
              onClick={() => resumeMutation.mutate()}
            >
              恢复
            </Button>
          )}
          {!isExam && editable && (
            <>
              <Button
                size="sm"
                disabled={submitMutation.isPending}
                onClick={() => submitMutation.mutate()}
              >
                提交
              </Button>
              <label className="inline-flex items-center gap-1 text-xs">
                <Checkbox
                  checked={autoSubmit}
                  onCheckedChange={(value) => setAutoSubmit(value === true)}
                />
                结束时自动提交
              </label>
              <Button
                size="sm"
                variant="outline"
                disabled={finishMutation.isPending}
                onClick={() => finishMutation.mutate()}
              >
                结束
              </Button>
            </>
          )}
        </div>
      </header>

      <Card>
        <CardHeader>
          <CardTitle className="text-base">摘要</CardTitle>
          <CardDescription>
            确认 {session.summary.confirmed_count}/{session.summary.question_count} · 待确认{' '}
            {session.summary.pending_count} · 失败 {session.summary.failed_count} · 确认分{' '}
            {session.summary.confirmed_score}/{session.summary.confirmed_max_score}
          </CardDescription>
        </CardHeader>
      </Card>

      {isExam && editable && (
        <p className="rounded-md border border-dashed p-3 text-sm text-muted-foreground">
          考试会话请在对应考试尝试页交卷；这里只保存草稿。
        </p>
      )}
      {error && (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      )}
      {session.questions.map((question) => (
        <QuestionCard
          key={`${question.question_id}-${question.user?.id ?? 'none'}-${
            question.user?.updated_at ?? 0
          }`}
          sessionId={session.id}
          question={question}
          editable={editable && !isExam ? true : editable}
        />
      ))}
      {!editable && (
        <p className="text-sm text-muted-foreground">
          会话已结束，页面只读；历史评分保留。
        </p>
      )}
    </div>
  )
}
