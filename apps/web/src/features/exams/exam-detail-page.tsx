import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { ArrowLeft } from 'lucide-react'
import { useState } from 'react'
import { Link, useNavigate, useParams } from 'react-router-dom'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import { useAqbClient } from '@/lib/client-context'
import { learningKeys } from '@/features/learning/query-keys'
import { errorMessage, formatDateTime, newIdempotencyKey } from '@/features/learning/shared'

export function ExamDetailPage() {
  const client = useAqbClient()
  const queryClient = useQueryClient()
  const navigate = useNavigate()
  const { id = '' } = useParams()
  const [error, setError] = useState<string | null>(null)
  const query = useQuery({
    queryKey: learningKeys.exams.detail(id),
    queryFn: () => client.exams.get(id),
    enabled: id !== '',
  })
  function refresh() {
    void queryClient.invalidateQueries({ queryKey: learningKeys.exams.all })
  }
  const startMutation = useMutation({
    mutationFn: () => client.exams.startAttempt(id, { shuffle_questions: false }, newIdempotencyKey()),
    onSuccess: (result) => {
      refresh()
      navigate(`/exams/attempts/${result.attempt.id}`)
    },
    onError: (value) => setError(errorMessage(value)),
  })
  const publishMutation = useMutation({
    mutationFn: () => client.exams.publish(id),
    onSuccess: refresh,
    onError: (value) => setError(errorMessage(value)),
  })
  const archiveMutation = useMutation({
    mutationFn: () => client.exams.archive(id),
    onSuccess: refresh,
    onError: (value) => setError(errorMessage(value)),
  })
  const restoreMutation = useMutation({
    mutationFn: () => client.exams.restore(id),
    onSuccess: refresh,
    onError: (value) => setError(errorMessage(value)),
  })

  if (query.isPending) return <Skeleton className="mx-auto h-48 w-full max-w-4xl" />
  if (query.isError) {
    return (
      <p role="alert" className="mx-auto max-w-4xl text-sm text-destructive">
        无法加载试卷：{errorMessage(query.error)}
      </p>
    )
  }
  const exam = query.data
  return (
    <div className="mx-auto flex max-w-4xl flex-col gap-4">
      <header className="space-y-1">
        <Link
          to="/exams"
          className="inline-flex items-center gap-1 text-sm text-muted-foreground hover:underline"
        >
          <ArrowLeft className="size-3" />
          返回考试
        </Link>
        <h1 className="text-2xl font-semibold tracking-tight">{exam.title}</h1>
        <div className="flex flex-wrap items-center gap-2 text-sm text-muted-foreground">
          <Badge variant="outline">{exam.status}</Badge>
          <Badge variant="outline">{exam.assembly_mode}</Badge>
          <span>
            {exam.question_count} 题 · {exam.total_score} 分 · {exam.duration_minutes} 分钟
          </span>
        </div>
        {exam.description && <p className="text-sm">{exam.description}</p>}
      </header>
      {error && (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      )}
      <div className="flex flex-wrap gap-2">
        <Button
          disabled={exam.status !== 'published' || startMutation.isPending}
          onClick={() => startMutation.mutate()}
        >
          开始新尝试
        </Button>
        <Button
          variant="outline"
          disabled={exam.status !== 'draft' || publishMutation.isPending}
          onClick={() => publishMutation.mutate()}
        >
          发布
        </Button>
        <Button
          variant="outline"
          disabled={exam.status === 'archived' || archiveMutation.isPending}
          onClick={() => archiveMutation.mutate()}
        >
          归档
        </Button>
        <Button
          variant="outline"
          disabled={exam.status !== 'archived' || restoreMutation.isPending}
          onClick={() => restoreMutation.mutate()}
        >
          恢复为草稿
        </Button>
      </div>
      <Card>
        <CardHeader>
          <CardTitle className="text-base">题目快照</CardTitle>
          <CardDescription>尝试开始后固定版本、顺序与分值。</CardDescription>
        </CardHeader>
        <CardContent>
          <ol className="space-y-2">
            {exam.questions.map((question) => (
              <li key={`${question.order_no}-${question.question_id}`} className="rounded border px-3 py-2">
                <p className="text-sm font-medium">
                  {question.order_no}. {question.stem}
                </p>
                <p className="text-xs text-muted-foreground">
                  {question.question_type} · {question.difficulty} · {question.score} 分
                </p>
              </li>
            ))}
          </ol>
        </CardContent>
      </Card>
      <Card>
        <CardHeader>
          <CardTitle className="text-base">尝试历史</CardTitle>
          <CardDescription>确认前不展示正式分数与答案。</CardDescription>
        </CardHeader>
        <CardContent>
          {exam.attempts.length === 0 ? (
            <p className="text-sm text-muted-foreground">还没有尝试。</p>
          ) : (
            <ul className="space-y-2">
              {exam.attempts.map((attempt) => (
                <li
                  key={attempt.id}
                  className="flex flex-wrap items-center justify-between gap-2 rounded border px-3 py-2"
                >
                  <div>
                    <Link className="font-medium hover:underline" to={`/exams/attempts/${attempt.id}`}>
                      尝试 {attempt.id.slice(0, 8)}
                    </Link>
                    <p className="text-xs text-muted-foreground">
                      开始 {formatDateTime(attempt.started_at)} · 截止{' '}
                      {formatDateTime(attempt.deadline_at)}
                    </p>
                  </div>
                  <Badge variant="outline">{attempt.status}</Badge>
                </li>
              ))}
            </ul>
          )}
        </CardContent>
      </Card>
    </div>
  )
}
