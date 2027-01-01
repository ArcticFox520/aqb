import { useMemo, useState } from 'react'
import { useMutation } from '@tanstack/react-query'
import { Link, useParams } from 'react-router-dom'
import { toast } from 'sonner'
import { Badge } from '@/components/ui/badge'
import { Button, buttonVariants } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Label } from '@/components/ui/label'
import { Textarea } from '@/components/ui/textarea'
import { QueryState } from '@/components/query-state'
import { DeleteConfirm } from '@/features/content/delete-confirm'
import {
  contentErrorMessage,
  useCategories,
  useContentInvalidation,
  useQuestion,
  useQuestionBanks,
  useQuestionReviews,
  useQuestionVersions,
  useReviewQuestion,
} from '@/features/content/content-hooks'
import { useAqbClient } from '@/lib/client-context'
import type {
  Category,
  Question,
  QuestionBank,
  QuestionVersion,
  ReviewStatus,
  QuestionStatus,
} from '@/lib/contracts/content'
import {
  DIFFICULTY_LABELS,
  QUESTION_TYPE_LABELS,
} from './question-form-schema'
import { QuestionVersionHistory } from './question-version-history'

const EMPTY_BANKS: QuestionBank[] = []
const EMPTY_CATEGORIES: Category[] = []

const reviewStatusLabels: Record<ReviewStatus, string> = {
  pending_review: '待审核',
  approved: '已通过',
  rejected: '已驳回',
}

const questionStatusLabels: Record<QuestionStatus, string> = {
  active: '启用',
  archived: '已归档',
}

function stringArray(value: unknown): string[] {
  return Array.isArray(value)
    ? value.filter((item): item is string => typeof item === 'string')
    : []
}

function optionLabel(question: Question, key: string): string {
  const option = question.options.find((candidate) => candidate.key === key)
  return option ? `${key}. ${option.text}` : key
}

function formatAnswer(question: Question): string {
  switch (question.type) {
    case 'single_choice':
      return typeof question.answer_json === 'string' &&
        question.answer_json !== ''
        ? optionLabel(question, question.answer_json)
        : '—'
    case 'multiple_choice': {
      const keys = stringArray(question.answer_json)
      return keys.length > 0
        ? keys.map((key) => optionLabel(question, key)).join('；')
        : '—'
    }
    case 'true_false':
      return typeof question.answer_json === 'boolean'
        ? question.answer_json
          ? '正确'
          : '错误'
        : '—'
    case 'fill_blank': {
      const blanks = stringArray(question.answer_json)
      return blanks.length > 0 ? blanks.join('；') : '—'
    }
    default:
      return question.reference_answer ?? '—'
  }
}

function formatTime(value: number): string {
  if (!value) {
    return '—'
  }
  return new Date(value).toLocaleString('zh-CN', { hour12: false })
}

export function QuestionDetailPage() {
  const params = useParams<{ id: string }>()
  const id = params.id
  const client = useAqbClient()
  const invalidate = useContentInvalidation()
  const questionQuery = useQuestion(id)
  const versionsQuery = useQuestionVersions(id)
  const reviewsQuery = useQuestionReviews(id)
  const reviewMutation = useReviewQuestion()
  const reviewEvents = Array.isArray(reviewsQuery.data)
    ? reviewsQuery.data
    : []
  const banksQuery = useQuestionBanks()
  const banks = banksQuery.data?.items ?? EMPTY_BANKS
  const question = questionQuery.data
  const categoriesQuery = useCategories(question?.bank_id)
  const categories = categoriesQuery.data?.items ?? EMPTY_CATEGORIES

  const [archiving, setArchiving] = useState<Question | null>(null)
  const [archiveError, setArchiveError] = useState<string | null>(null)
  const [restoringVersion, setRestoringVersion] =
    useState<QuestionVersion | null>(null)
  const [restoreVersionError, setRestoreVersionError] = useState<
    string | null
  >(null)
  const [reviewError, setReviewError] = useState<string | null>(null)
  const [rejectOpen, setRejectOpen] = useState(false)
  const [rejectReason, setRejectReason] = useState('')
  const [rejectError, setRejectError] = useState<string | null>(null)

  const archiveMutation = useMutation({
    mutationFn: ({
      id: questionId,
      expectedRevision,
    }: {
      id: string
      expectedRevision: number
    }) => client.questions.delete(questionId, expectedRevision),
  })
  const restoreQuestionMutation = useMutation({
    mutationFn: ({
      id: questionId,
      expectedRevision,
    }: {
      id: string
      expectedRevision: number
    }) => client.questions.restore(questionId, expectedRevision),
  })
  const restoreVersionMutation = useMutation({
    mutationFn: ({
      id: questionId,
      versionNo,
      expectedRevision,
    }: {
      id: string
      versionNo: number
      expectedRevision: number
    }) =>
      client.questions.restoreVersion(questionId, versionNo, expectedRevision),
  })

  const bankName = useMemo(() => {
    if (!question) {
      return ''
    }
    return (
      banks.find((bank) => bank.id === question.bank_id)?.name ??
      question.bank_id
    )
  }, [banks, question])
  const categoryName = useMemo(() => {
    if (!question) {
      return ''
    }
    if (question.category_id === null) {
      return '未分类'
    }
    return (
      categories.find((category) => category.id === question.category_id)
        ?.name ?? question.category_id
    )
  }, [categories, question])

  async function confirmArchive() {
    if (archiving === null) {
      return
    }
    setArchiveError(null)
    try {
      await archiveMutation.mutateAsync({
        id: archiving.id,
        expectedRevision: archiving.revision,
      })
      await invalidate.questions()
      toast.success('题目已归档')
      setArchiving(null)
    } catch (error) {
      const message = contentErrorMessage(error)
      setArchiveError(message)
      toast.error(message)
    }
  }

  async function restoreDeleted() {
    if (question === undefined) {
      return
    }
    try {
      await restoreQuestionMutation.mutateAsync({
        id: question.id,
        expectedRevision: question.revision,
      })
      await invalidate.questions()
      toast.success('题目已恢复')
    } catch (error) {
      toast.error(contentErrorMessage(error))
    }
  }

  async function confirmRestoreVersion() {
    if (restoringVersion === null || question === undefined) {
      return
    }
    setRestoreVersionError(null)
    try {
      await restoreVersionMutation.mutateAsync({
        id: question.id,
        versionNo: restoringVersion.version_no,
        expectedRevision: question.revision,
      })
      await invalidate.questions()
      toast.success('已恢复版本')
      setRestoringVersion(null)
    } catch (error) {
      const message = contentErrorMessage(error)
      setRestoreVersionError(message)
      toast.error(message)
    }
  }

  async function confirmQuestion() {
    if (question === undefined) {
      return
    }
    setReviewError(null)
    try {
      await reviewMutation.mutateAsync({
        id: question.id,
        request: {
          expected_revision: question.revision,
          action: 'confirm',
          reason: null,
        },
      })
      toast.success('题目已通过审核')
    } catch (error) {
      const message = contentErrorMessage(error)
      setReviewError(message)
      toast.error(message)
    }
  }

  async function submitReject() {
    if (question === undefined) {
      return
    }
    const reason = rejectReason.trim()
    if (reason === '') {
      setRejectError('驳回原因不能为空')
      return
    }
    setRejectError(null)
    setReviewError(null)
    try {
      await reviewMutation.mutateAsync({
        id: question.id,
        request: {
          expected_revision: question.revision,
          action: 'reject',
          reason,
        },
      })
      toast.success('题目已驳回')
      setRejectOpen(false)
      setRejectReason('')
    } catch (error) {
      const message = contentErrorMessage(error)
      setRejectError(message)
      toast.error(message)
    }
  }

  return (
    <div className="mx-auto flex max-w-5xl flex-col gap-5">
      <header className="flex flex-col gap-3 sm:flex-row sm:items-end sm:justify-between">
        <div className="space-y-1">
          <p className="text-[11px] font-medium tracking-[0.22em] text-muted-foreground uppercase">
            Phase 3 · Question Bank Core
          </p>
          <h1 className="text-3xl font-semibold tracking-tight">题目详情</h1>
        </div>
        {question ? (
          <div className="flex flex-wrap items-center gap-2">
            {question.deleted_at === null ? (
              <>
                <Link
                  to={`/questions/${question.id}/edit`}
                  aria-label="编辑题目"
                  className={buttonVariants({
                    size: 'sm',
                    variant: 'outline',
                  })}
                >
                  编辑
                </Link>
                <Button
                  size="sm"
                  variant="destructive"
                  aria-label="归档题目"
                  onClick={() => {
                    setArchiveError(null)
                    setArchiving(question)
                  }}
                >
                  归档
                </Button>
              </>
            ) : (
              <Button
                size="sm"
                variant="outline"
                aria-label="恢复题目"
                disabled={restoreQuestionMutation.isPending}
                onClick={() => void restoreDeleted()}
              >
                恢复
              </Button>
            )}
          </div>
        ) : null}
      </header>

      <QueryState
        isLoading={questionQuery.isPending}
        isError={questionQuery.isError}
        error={questionQuery.error}
        onRetry={() => void questionQuery.refetch()}
      >
        {question ? (
          <div className="flex flex-col gap-5">
            <section className="flex flex-col gap-3 rounded-xl border bg-card p-4 md:p-6">
              <div className="flex flex-wrap items-center gap-2">
                <Badge>{QUESTION_TYPE_LABELS[question.type]}</Badge>
                <Badge variant="outline">
                  {DIFFICULTY_LABELS[question.difficulty]}
                </Badge>
                <Badge
                  variant={
                    question.review_status === 'rejected'
                      ? 'destructive'
                      : question.review_status === 'pending_review'
                        ? 'outline'
                        : 'default'
                  }
                >
                  {reviewStatusLabels[question.review_status]}
                </Badge>
                <Badge variant="outline">
                  {questionStatusLabels[question.status]}
                </Badge>
                <span className="text-xs text-muted-foreground">
                  当前版本 v{question.current_version_no}
                </span>
              </div>
              {question.rejected_reason ? (
                <p
                  role="alert"
                  className="rounded-lg border border-destructive/30 bg-destructive/5 p-3 text-sm text-destructive"
                >
                  驳回原因：{question.rejected_reason}
                </p>
              ) : null}
              <h2 className="text-2xl font-semibold tracking-tight">
                {question.stem}
              </h2>
              <div className="flex flex-wrap gap-3 text-sm text-muted-foreground">
                <span>题库：{bankName}</span>
                <span>分类：{categoryName}</span>
                <span>分值：{question.default_score}</span>
                <span>更新时间：{formatTime(question.updated_at)}</span>
              </div>
              {question.tags.length > 0 ? (
                <div className="flex flex-wrap items-center gap-2 text-sm">
                  <span className="text-muted-foreground">标签：</span>
                  {question.tags.map((tag) => (
                    <Badge key={tag.id} variant="outline">
                      {tag.name}
                    </Badge>
                  ))}
                </div>
              ) : null}
              {question.knowledge_points.length > 0 ? (
                <div className="flex flex-wrap items-center gap-2 text-sm">
                  <span className="text-muted-foreground">知识点：</span>
                  {question.knowledge_points.map((point) => (
                    <Badge key={point.id} variant="outline">
                      {point.name}
                      {point.is_primary ? '（主）' : ''}
                    </Badge>
                  ))}
                </div>
              ) : null}
            </section>

            <section className="flex flex-col gap-3 rounded-xl border bg-card p-4">
              <h2 className="text-lg font-semibold">题目内容</h2>
              {question.options.length > 0 ? (
                <ol className="flex flex-col gap-1 text-sm">
                  {question.options.map((option) => (
                    <li key={option.key}>
                      {option.key}. {option.text}
                    </li>
                  ))}
                </ol>
              ) : null}
              <div className="text-sm">
                <span className="text-muted-foreground">正确答案：</span>
                {formatAnswer(question)}
              </div>
              {question.reference_answer ? (
                <div className="text-sm">
                  <span className="text-muted-foreground">参考答案：</span>
                  {question.reference_answer}
                </div>
              ) : null}
              {question.explanation ? (
                <div className="text-sm">
                  <span className="text-muted-foreground">解析：</span>
                  {question.explanation}
                </div>
              ) : null}
              {question.scoring_rubric.length > 0 ? (
                <div className="flex flex-col gap-1 text-sm">
                  <p className="text-muted-foreground">评分标准：</p>
                  <ul className="list-inside list-disc space-y-1">
                    {question.scoring_rubric.map((point, index) => (
                      <li key={`${point.point}-${index}`}>
                        {point.point}（{point.score} 分）
                        {point.description ? `：${point.description}` : ''}
                      </li>
                    ))}
                  </ul>
                </div>
              ) : null}
            </section>

            {question.review_status === 'pending_review' &&
            question.ai_generated &&
            question.deleted_at === null ? (
              <section
                aria-label="AI 审核"
                className="flex flex-col gap-3 rounded-xl border bg-card p-4"
              >
                <h2 className="text-lg font-semibold">AI 审核</h2>
                <p className="text-sm text-muted-foreground">
                  AI 生成的题目必须人工审核通过后才会进入正式题库；驳回时必须填写原因。
                </p>
                <div className="flex flex-wrap gap-2">
                  <Button
                    size="sm"
                    disabled={reviewMutation.isPending}
                    onClick={() => void confirmQuestion()}
                  >
                    {reviewMutation.isPending ? '提交中…' : '确认通过'}
                  </Button>
                  <Button
                    size="sm"
                    variant="destructive"
                    disabled={reviewMutation.isPending}
                    onClick={() => {
                      setRejectReason('')
                      setRejectError(null)
                      setRejectOpen(true)
                    }}
                  >
                    驳回
                  </Button>
                </div>
                {reviewError ? (
                  <p role="alert" className="text-sm text-destructive">
                    {reviewError}
                  </p>
                ) : null}
              </section>
            ) : null}

            <section className="flex flex-col gap-2 rounded-xl border bg-card p-4">
              <h2 className="text-lg font-semibold">来源</h2>
              {question.source.snapshot ? (
                <>
                  <p className="text-sm">
                    来源资料：{question.source.snapshot.title}
                  </p>
                  <p className="text-sm">
                    原始文件：{question.source.snapshot.original_filename}
                  </p>
                  <p className="text-sm">
                    资料 ID：{question.source.snapshot.document_id}
                  </p>
                  <p className="text-sm">
                    页码：
                    {question.source.snapshot.page_numbers.length > 0
                      ? question.source.snapshot.page_numbers.join(', ')
                      : '—'}
                  </p>
                </>
              ) : question.source.document_id ? (
                <p className="text-sm text-destructive">
                  来源资料：{question.source.document_id}（来源快照缺失）
                </p>
              ) : (
                <p className="text-sm text-muted-foreground">无来源资料</p>
              )}
              {question.source.excerpt ? (
                <p className="text-sm">
                  来源摘录：{question.source.excerpt}
                </p>
              ) : null}
            </section>

            <section
              aria-label="审核记录"
              className="flex flex-col gap-2 rounded-xl border bg-card p-4"
            >
              <h2 className="text-lg font-semibold">审核记录</h2>
              <QueryState
                isLoading={reviewsQuery.isPending}
                isError={reviewsQuery.isError}
                error={reviewsQuery.error}
                onRetry={() => void reviewsQuery.refetch()}
              >
                {reviewEvents.length === 0 ? (
                  <p className="text-sm text-muted-foreground">
                    暂无审核记录
                  </p>
                ) : (
                  <ul className="space-y-2 text-sm">
                    {reviewEvents.map((event) => (
                      <li
                        key={event.id}
                        className="rounded-lg border bg-muted/20 p-2"
                      >
                        <p>
                          {event.action === 'confirm'
                            ? '确认通过'
                            : '驳回'}
                          ：{reviewStatusLabels[event.from_status]} →{' '}
                          {reviewStatusLabels[event.to_status]}
                        </p>
                        <p className="text-xs text-muted-foreground">
                          时间：{formatTime(event.created_at)}
                        </p>
                        {event.reason ? (
                          <p className="text-xs text-destructive">
                            原因：{event.reason}
                          </p>
                        ) : null}
                      </li>
                    ))}
                  </ul>
                )}
              </QueryState>
            </section>

            <QueryState
              isLoading={versionsQuery.isPending}
              isError={versionsQuery.isError}
              error={versionsQuery.error}
              onRetry={() => void versionsQuery.refetch()}
            >
              <QuestionVersionHistory
                versions={versionsQuery.data?.items ?? []}
                currentVersionNo={question.current_version_no}
                canRestore={question.deleted_at === null}
                onRestore={(version) => {
                  setRestoreVersionError(null)
                  setRestoringVersion(version)
                }}
              />
            </QueryState>
          </div>
        ) : null}
      </QueryState>

      <DeleteConfirm
        open={archiving !== null}
        onOpenChange={(open) => {
          if (!open) {
            setArchiving(null)
            setArchiveError(null)
          }
        }}
        title="归档题目"
        description={
          archiving === null
            ? ''
            : `确认归档「${archiving.stem}」？归档后默认列表不可见，可在“包含已删除”筛选中恢复。`
        }
        confirmLabel="归档"
        pending={archiveMutation.isPending}
        error={archiveError}
        onConfirm={() => void confirmArchive()}
      />

      <DeleteConfirm
        open={restoringVersion !== null}
        onOpenChange={(open) => {
          if (!open) {
            setRestoringVersion(null)
            setRestoreVersionError(null)
          }
        }}
        title="恢复版本"
        description={
          restoringVersion === null
            ? ''
            : `确认恢复至版本 ${restoringVersion.version_no}？将生成新的当前版本。`
        }
        confirmLabel="恢复"
        pending={restoreVersionMutation.isPending}
        error={restoreVersionError}
        onConfirm={() => void confirmRestoreVersion()}
      />

      <Dialog
        open={rejectOpen}
        onOpenChange={(open) => {
          if (!open) {
            setRejectOpen(false)
            setRejectError(null)
          }
        }}
      >
        <DialogContent className="sm:max-w-lg">
          <DialogHeader>
            <DialogTitle>驳回题目</DialogTitle>
            <DialogDescription>
              驳回原因会写入题目审核记录，并同步到生成项。
            </DialogDescription>
          </DialogHeader>
          <form
            className="flex flex-col gap-3"
            onSubmit={(event) => {
              event.preventDefault()
              void submitReject()
            }}
          >
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="question-reject-reason">驳回原因</Label>
              <Textarea
                id="question-reject-reason"
                placeholder="说明需要修改的原因"
                value={rejectReason}
                onChange={(event) => {
                  setRejectReason(event.target.value)
                  setRejectError(null)
                }}
              />
            </div>
            {rejectError ? (
              <p role="alert" className="text-sm text-destructive">
                {rejectError}
              </p>
            ) : null}
            <DialogFooter>
              <Button
                type="button"
                variant="outline"
                disabled={reviewMutation.isPending}
                onClick={() => setRejectOpen(false)}
              >
                取消
              </Button>
              <Button
                type="submit"
                variant="destructive"
                disabled={reviewMutation.isPending}
              >
                {reviewMutation.isPending ? '驳回中…' : '驳回'}
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </div>
  )
}
