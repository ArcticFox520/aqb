import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { ArrowLeft } from 'lucide-react'
import { useState } from 'react'
import { Link, useParams } from 'react-router-dom'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Skeleton } from '@/components/ui/skeleton'
import { Textarea } from '@/components/ui/textarea'
import { useAqbClient } from '@/lib/client-context'
import { learningKeys } from '@/features/learning/query-keys'
import { errorMessage, formatDateTime, newIdempotencyKey } from '@/features/learning/shared'

export function GradingDetailPage() {
  const client = useAqbClient()
  const queryClient = useQueryClient()
  const { id = '' } = useParams()
  const [score, setScore] = useState('')
  const [reason, setReason] = useState('')
  const [rejectReason, setRejectReason] = useState('')
  const [error, setError] = useState<string | null>(null)
  const detailQuery = useQuery({
    queryKey: learningKeys.grading.detail(id),
    queryFn: () => client.grading.get(id),
    enabled: id !== '',
  })
  function refresh() {
    void queryClient.invalidateQueries({ queryKey: learningKeys.grading.all })
  }
  const confirmMutation = useMutation({
    mutationFn: () => client.grading.confirm(id, newIdempotencyKey()),
    onSuccess: () => {
      setError(null)
      refresh()
    },
    onError: (value) => setError(errorMessage(value)),
  })
  const adjustMutation = useMutation({
    mutationFn: () =>
      client.grading.adjust(
        id,
        { score: Number(score), reason },
        newIdempotencyKey(),
      ),
    onSuccess: () => {
      setError(null)
      refresh()
    },
    onError: (value) => setError(errorMessage(value)),
  })
  const rejectMutation = useMutation({
    mutationFn: () =>
      client.grading.reject(id, { reason: rejectReason }, newIdempotencyKey()),
    onSuccess: () => {
      setError(null)
      refresh()
    },
    onError: (value) => setError(errorMessage(value)),
  })
  const regradeMutation = useMutation({
    mutationFn: () => client.grading.regrade(id, newIdempotencyKey()),
    onSuccess: () => {
      setError(null)
      refresh()
    },
    onError: (value) => setError(errorMessage(value)),
  })

  if (detailQuery.isPending) {
    return <Skeleton className="mx-auto h-48 w-full max-w-4xl" />
  }
  if (detailQuery.isError) {
    return (
      <p role="alert" className="mx-auto max-w-4xl text-sm text-destructive">
        无法加载评分详情：{errorMessage(detailQuery.error)}
      </p>
    )
  }
  const detail = detailQuery.data
  const canConfirm = detail.status === 'pending_confirmation'
  const canAdjust = detail.is_current && detail.status !== 'superseded'
  const canReject = detail.status === 'pending_confirmation'
  const canRegrade =
    detail.is_current && ['pending_confirmation', 'rejected', 'failed'].includes(detail.status)

  return (
    <div className="mx-auto flex max-w-4xl flex-col gap-4">
      <header className="space-y-1">
        <Link
          to="/grading"
          className="inline-flex items-center gap-1 text-sm text-muted-foreground hover:underline"
        >
          <ArrowLeft className="size-3" />
          返回阅卷
        </Link>
        <h1 className="text-2xl font-semibold tracking-tight">评分详情</h1>
        <div className="flex flex-wrap items-center gap-2">
          <Badge variant="outline">{detail.method}</Badge>
          <Badge variant={detail.status === 'failed' ? 'destructive' : 'outline'}>
            {detail.status}
          </Badge>
          <Badge variant="outline">第 {detail.attempt_no} 次</Badge>
          <span className="text-xs text-muted-foreground">
            更新 {formatDateTime(detail.updated_at)}
          </span>
        </div>
      </header>

      <Card>
        <CardHeader>
          <CardTitle className="text-base">{detail.question.stem}</CardTitle>
          <CardDescription>
            {detail.session_type} · {detail.answer.answer_mode}
          </CardDescription>
        </CardHeader>
        <CardContent className="space-y-2 text-sm">
          <p className="whitespace-pre-wrap">
            作答：{detail.answer.answer_text || JSON.stringify(detail.answer.answer_json)}
          </p>
          {detail.question.reference_answer && (
            <p className="text-muted-foreground">
              参考答案：{detail.question.reference_answer}
            </p>
          )}
          {detail.question.explanation && (
            <p className="text-muted-foreground">解析：{detail.question.explanation}</p>
          )}
          <p>
            原始分：{detail.raw_score ?? '—'} / {detail.max_score} · 最终分：
            {detail.final_score ?? '待确认'}
          </p>
          {detail.reason && <p>评分理由：{detail.reason}</p>}
          {detail.loss_reason && <p>扣分原因：{detail.loss_reason}</p>}
          {detail.suggestions && <p>建议：{detail.suggestions}</p>}
          {detail.failure_code && (
            <p className="text-destructive">
              失败：{detail.failure_code} {detail.failure_message}
            </p>
          )}
          {detail.attachments.length > 0 && (
            <ul className="list-disc pl-5 text-muted-foreground">
              {detail.attachments.map((attachment) => (
                <li key={attachment.id}>
                  {attachment.original_filename} · {attachment.recognition_status}
                </li>
              ))}
            </ul>
          )}
        </CardContent>
      </Card>

      {detail.adjustments.length > 0 && (
        <Card>
          <CardHeader>
            <CardTitle className="text-base">调整历史</CardTitle>
          </CardHeader>
          <CardContent>
            <ul className="space-y-1 text-sm">
              {detail.adjustments.map((item) => (
                <li key={item.id}>
                  #{item.sequence}: {item.before_score} → {item.after_score} · {item.reason} ·{' '}
                  {formatDateTime(item.adjusted_at)}
                </li>
              ))}
            </ul>
          </CardContent>
        </Card>
      )}

      {error && (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      )}
      <div className="flex flex-wrap gap-2">
        <Button
          disabled={!canConfirm || confirmMutation.isPending}
          onClick={() => confirmMutation.mutate()}
        >
          确认
        </Button>
        <Button
          variant="outline"
          disabled={!canRegrade || regradeMutation.isPending}
          onClick={() => regradeMutation.mutate()}
        >
          重判
        </Button>
      </div>

      {canAdjust && (
        <Card>
          <CardHeader>
            <CardTitle className="text-base">人工改分</CardTitle>
            <CardDescription>分数必须在 0 到满分之间，原因必填。</CardDescription>
          </CardHeader>
          <CardContent className="space-y-2">
            <Label htmlFor="grading-score">分数</Label>
            <Input
              id="grading-score"
              type="number"
              step="0.01"
              value={score}
              onChange={(event) => setScore(event.target.value)}
            />
            <Label htmlFor="grading-reason">原因</Label>
            <Textarea
              id="grading-reason"
              value={reason}
              onChange={(event) => setReason(event.target.value)}
              rows={2}
            />
            <Button
              disabled={adjustMutation.isPending || reason.trim() === ''}
              onClick={() => adjustMutation.mutate()}
            >
              保存改分
            </Button>
          </CardContent>
        </Card>
      )}

      {canReject && (
        <Card>
          <CardHeader>
            <CardTitle className="text-base">驳回</CardTitle>
            <CardDescription>驳回保留原始分但不进入正式成绩。</CardDescription>
          </CardHeader>
          <CardContent className="space-y-2">
            <Textarea
              aria-label="驳回原因"
              value={rejectReason}
              onChange={(event) => setRejectReason(event.target.value)}
              rows={2}
              placeholder="驳回原因"
            />
            <Button
              variant="outline"
              disabled={rejectMutation.isPending || rejectReason.trim() === ''}
              onClick={() => rejectMutation.mutate()}
            >
              驳回评分
            </Button>
          </CardContent>
        </Card>
      )}
    </div>
  )
}
