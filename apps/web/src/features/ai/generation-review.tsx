import { useState } from 'react'
import { toast } from 'sonner'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Label } from '@/components/ui/label'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { Textarea } from '@/components/ui/textarea'
import { contentErrorMessage } from '@/features/content/content-hooks'
import {
  DIFFICULTY_LABELS,
  QUESTION_TYPE_LABELS,
} from '@/features/questions/question-form-schema'
import { Link } from 'react-router-dom'
import type {
  GenerationCounts,
  GenerationItem,
  GenerationReviewRequest,
  GenerationReviewResult,
} from '@/lib/contracts/ai'
import { useConfirmGeneration, useRejectGeneration } from './content-hooks'
import { QUESTION_REVIEW_STATUS_LABELS } from './labels'

function asRecord(value: unknown): Record<string, unknown> | null {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null
}

function snapshotValue(item: GenerationItem): Record<string, unknown> {
  return asRecord(item.question_snapshot) ?? {}
}

function snapshotStem(item: GenerationItem): string {
  const stem = snapshotValue(item).stem
  return typeof stem === 'string' && stem.trim() !== '' ? stem : '—'
}

function snapshotType(item: GenerationItem): string {
  const type = snapshotValue(item).type
  return typeof type === 'string'
    ? (QUESTION_TYPE_LABELS[type as keyof typeof QUESTION_TYPE_LABELS] ??
        type)
    : '—'
}

function snapshotDifficulty(item: GenerationItem): string {
  const difficulty = snapshotValue(item).difficulty
  return typeof difficulty === 'string'
    ? (DIFFICULTY_LABELS[
        difficulty as keyof typeof DIFFICULTY_LABELS
      ] ?? difficulty)
    : '—'
}

function reviewStatusVariant(status: GenerationItem['review_status']) {
  if (status === 'approved') {
    return 'default' as const
  }
  if (status === 'rejected') {
    return 'destructive' as const
  }
  return 'outline' as const
}

interface RejectTarget {
  all?: boolean
  question_ids?: string[]
  label: string
}

interface GenerationReviewProps {
  generationId: string
  items: GenerationItem[]
  counts: GenerationCounts
  onRefresh: () => void
  refreshing?: boolean
}

export function GenerationReview({
  generationId,
  items,
  counts,
  onRefresh,
  refreshing = false,
}: GenerationReviewProps) {
  const confirmMutation = useConfirmGeneration()
  const rejectMutation = useRejectGeneration()
  const [selected, setSelected] = useState<Set<string>>(new Set())
  const [reviewResult, setReviewResult] =
    useState<GenerationReviewResult | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [rejectTarget, setRejectTarget] = useState<RejectTarget | null>(
    null,
  )
  const [rejectReason, setRejectReason] = useState('')
  const [rejectError, setRejectError] = useState<string | null>(null)

  const pendingIds = items
    .filter(
      (item) =>
        item.review_status === 'pending_review' &&
        item.question_id !== null,
    )
    .map((item) => item.question_id as string)
  const pending = confirmMutation.isPending || rejectMutation.isPending

  function toggle(questionId: string, checked: boolean) {
    setSelected((previous) => {
      const next = new Set(previous)
      if (checked) {
        next.add(questionId)
      } else {
        next.delete(questionId)
      }
      return next
    })
  }

  async function confirm(request: GenerationReviewRequest) {
    setError(null)
    setReviewResult(null)
    try {
      const result = await confirmMutation.mutateAsync({
        id: generationId,
        request,
      })
      setReviewResult(result)
      setSelected(new Set())
      toast.success('批量确认完成')
    } catch (caught) {
      const message = contentErrorMessage(caught)
      setError(message)
      toast.error(message)
    }
  }

  function openReject(target: RejectTarget) {
    setRejectReason('')
    setRejectError(null)
    setRejectTarget(target)
  }

  async function submitReject() {
    if (rejectTarget === null) {
      return
    }
    const reason = rejectReason.trim()
    if (reason === '') {
      setRejectError('驳回原因不能为空')
      return
    }
    setRejectError(null)
    setError(null)
    setReviewResult(null)
    const request: GenerationReviewRequest = {
      reason,
    }
    if (rejectTarget.all) {
      request.all = true
    } else {
      request.question_ids = rejectTarget.question_ids ?? []
    }
    try {
      const result = await rejectMutation.mutateAsync({
        id: generationId,
        request,
      })
      setReviewResult(result)
      setSelected(new Set())
      setRejectTarget(null)
      toast.success('批量驳回完成')
    } catch (caught) {
      const message = contentErrorMessage(caught)
      setRejectError(message)
      toast.error(message)
    }
  }

  const selectedIds = Array.from(selected)

  return (
    <section
      aria-label="生成题目审核"
      className="flex flex-col gap-3 rounded-xl border bg-card p-4"
    >
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="space-y-1">
          <h2 className="text-lg font-semibold">审核生成题目</h2>
          <p className="text-xs text-muted-foreground">
            总计 {counts.total} · 待审核 {counts.pending_review} · 已通过{' '}
            {counts.approved} · 已驳回 {counts.rejected}
          </p>
        </div>
        <Button
          size="sm"
          variant="outline"
          disabled={refreshing}
          onClick={onRefresh}
        >
          {refreshing ? '刷新中…' : '刷新'}
        </Button>
      </div>

      <div className="flex flex-wrap gap-2">
        <Button
          size="sm"
          disabled={pending || selectedIds.length === 0}
          onClick={() => void confirm({ question_ids: selectedIds })}
        >
          确认选中（{selectedIds.length}）
        </Button>
        <Button
          size="sm"
          variant="outline"
          disabled={pending || pendingIds.length === 0}
          onClick={() => void confirm({ all: true })}
        >
          全部确认
        </Button>
        <Button
          size="sm"
          variant="destructive"
          disabled={pending || selectedIds.length === 0}
          onClick={() =>
            openReject({
              question_ids: selectedIds,
              label: `选中的 ${selectedIds.length} 道题`,
            })
          }
        >
          驳回选中
        </Button>
        <Button
          size="sm"
          variant="outline"
          disabled={pending || pendingIds.length === 0}
          onClick={() =>
            openReject({ all: true, label: '全部待审核题目' })
          }
        >
          全部驳回
        </Button>
      </div>

      {error ? (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      ) : null}

      {reviewResult ? (
        <section
          aria-label="审核结果"
          className="rounded-lg border bg-muted/30 p-3 text-sm"
        >
          <p>
            本次通过 {reviewResult.approved} · 本次驳回{' '}
            {reviewResult.rejected}
          </p>
          <p className="text-muted-foreground">
            当前总计 {reviewResult.counts.total} · 待审核{' '}
            {reviewResult.counts.pending_review} · 已通过{' '}
            {reviewResult.counts.approved} · 已驳回{' '}
            {reviewResult.counts.rejected}
          </p>
          {reviewResult.skipped.length > 0 ? (
            <div className="mt-2">
              <p className="font-medium">跳过 {reviewResult.skipped.length} 项</p>
              <ul className="list-inside list-disc text-xs text-muted-foreground">
                {reviewResult.skipped.map((entry) => (
                  <li key={entry.question_id}>
                    {entry.question_id}：{entry.reason}
                  </li>
                ))}
              </ul>
            </div>
          ) : null}
        </section>
      ) : null}

      {items.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          暂无生成题目；任务可能仍在运行，或未生成有效题目。
        </p>
      ) : (
        <div className="overflow-hidden rounded-lg border">
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead className="w-10">选择</TableHead>
                <TableHead>题目</TableHead>
                <TableHead>题型 / 难度</TableHead>
                <TableHead>审核状态</TableHead>
                <TableHead>操作</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {items.map((item) => {
                const questionId = item.question_id
                const selectable =
                  questionId !== null &&
                  item.review_status === 'pending_review'
                return (
                  <TableRow key={item.id}>
                    <TableCell>
                      <input
                        type="checkbox"
                        className="size-4"
                        aria-label={`选择生成题目 ${snapshotStem(item)}`}
                        disabled={!selectable}
                        checked={
                          questionId !== null &&
                          selected.has(questionId)
                        }
                        onChange={(event) =>
                          questionId !== null &&
                          toggle(questionId, event.target.checked)
                        }
                      />
                    </TableCell>
                    <TableCell className="max-w-md">
                      <p className="font-medium">{snapshotStem(item)}</p>
                      {item.rejected_reason ? (
                        <p className="text-xs text-destructive">
                          驳回原因：{item.rejected_reason}
                        </p>
                      ) : null}
                    </TableCell>
                    <TableCell className="text-xs text-muted-foreground">
                      {snapshotType(item)} · {snapshotDifficulty(item)}
                    </TableCell>
                    <TableCell>
                      <Badge variant={reviewStatusVariant(item.review_status)}>
                        {QUESTION_REVIEW_STATUS_LABELS[item.review_status]}
                      </Badge>
                    </TableCell>
                    <TableCell>
                      {questionId ? (
                        <Link
                          to={`/questions/${questionId}`}
                          className="text-sm underline-offset-4 hover:underline"
                        >
                          查看题目
                        </Link>
                      ) : (
                        '—'
                      )}
                    </TableCell>
                  </TableRow>
                )
              })}
            </TableBody>
          </Table>
        </div>
      )}

      <Dialog
        open={rejectTarget !== null}
        onOpenChange={(open) => {
          if (!open) {
            setRejectTarget(null)
            setRejectError(null)
          }
        }}
      >
        <DialogContent className="sm:max-w-lg">
          <DialogHeader>
            <DialogTitle>驳回生成题目</DialogTitle>
            <DialogDescription>
              将驳回{rejectTarget?.label ?? ''}，驳回原因会写入题目和审核记录。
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
              <Label htmlFor="generation-reject-reason">驳回原因</Label>
              <Textarea
                id="generation-reject-reason"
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
                disabled={rejectMutation.isPending}
                onClick={() => setRejectTarget(null)}
              >
                取消
              </Button>
              <Button
                type="submit"
                variant="destructive"
                disabled={rejectMutation.isPending}
              >
                {rejectMutation.isPending ? '驳回中…' : '驳回'}
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </section>
  )
}
