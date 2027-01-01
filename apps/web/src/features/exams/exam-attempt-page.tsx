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

export function ExamAttemptPage() {
  const client = useAqbClient()
  const queryClient = useQueryClient()
  const navigate = useNavigate()
  const { id = '' } = useParams()
  const [error, setError] = useState<string | null>(null)
  const query = useQuery({
    queryKey: learningKeys.exams.attempt(id),
    queryFn: () => client.exams.getAttempt(id),
    enabled: id !== '',
    refetchInterval: (state) => {
      const data = state.state.data
      if (!data) return false
      return data.attempt.status === 'submitted' ? 4000 : false
    },
  })
  const submitMutation = useMutation({
    mutationFn: () => client.exams.submitAttempt(id, newIdempotencyKey()),
    onSuccess: () => {
      setError(null)
      void queryClient.invalidateQueries({ queryKey: learningKeys.exams.all })
    },
    onError: (value) => setError(errorMessage(value)),
  })

  if (query.isPending) return <Skeleton className="mx-auto h-48 w-full max-w-4xl" />
  if (query.isError) {
    return (
      <p role="alert" className="mx-auto max-w-4xl text-sm text-destructive">
        无法加载考试尝试：{errorMessage(query.error)}
      </p>
    )
  }
  const detail = query.data
  const attempt = detail.attempt
  const session = detail.session
  return (
    <div className="mx-auto flex max-w-4xl flex-col gap-4">
      <header className="space-y-1">
        <Link
          to={`/exams/${attempt.exam_id}`}
          className="inline-flex items-center gap-1 text-sm text-muted-foreground hover:underline"
        >
          <ArrowLeft className="size-3" />
          返回试卷
        </Link>
        <h1 className="text-2xl font-semibold tracking-tight">
          考试尝试 {attempt.id.slice(0, 8)}
        </h1>
        <div className="flex flex-wrap gap-2 text-sm">
          <Badge variant="outline">{attempt.status}</Badge>
          <span className="text-muted-foreground">
            开始 {formatDateTime(attempt.started_at)} · 截止 {formatDateTime(attempt.deadline_at)}
          </span>
        </div>
      </header>
      {error && (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      )}
      <Card>
        <CardHeader>
          <CardTitle className="text-base">状态</CardTitle>
          <CardDescription>
            {attempt.status === 'in_progress' && '作答中；保存草稿后在此交卷。'}
            {attempt.status === 'submitted' && '阅卷中：每待确认、失败或驳回记录都会阻止正式确认。'}
            {attempt.status === 'confirmed' && '已正式确认，结果已揭晓。'}
          </CardDescription>
        </CardHeader>
        <CardContent className="space-y-2 text-sm">
          <p>
            已确认 {attempt.confirmed_count}/{attempt.question_count} · 待确认{' '}
            {attempt.pending_count} · 失败 {attempt.failed_count} · 驳回 {attempt.rejected_count}
          </p>
          {detail.revealed && (
            <p>
              正式分：{attempt.confirmed_score ?? 0} / {attempt.max_score}
            </p>
          )}
          <div className="flex flex-wrap gap-2">
            {attempt.status === 'in_progress' && (
              <>
                <Button
                  variant="outline"
                  onClick={() => navigate(`/practice/sessions/${session.id}`)}
                >
                  去作答
                </Button>
                <Button
                  disabled={submitMutation.isPending}
                  onClick={() => submitMutation.mutate()}
                >
                  交卷
                </Button>
              </>
            )}
            <Button
              variant="outline"
              onClick={() => navigate(`/practice/sessions/${session.id}`)}
            >
              查看作答详情
            </Button>
          </div>
        </CardContent>
      </Card>
      {detail.revealed && (
        <Card>
          <CardHeader>
            <CardTitle className="text-base">结果揭晓</CardTitle>
            <CardDescription>每题最终分与正确答案来自固定版本快照。</CardDescription>
          </CardHeader>
          <CardContent>
            <ul className="space-y-2">
              {session.questions.map((question) => (
                <li key={question.question_id} className="rounded border px-3 py-2">
                  <p className="text-sm font-medium">{question.stem}</p>
                  <p className="text-xs text-muted-foreground">
                    最终分 {question.reveal?.final_score ?? '—'} / {question.score} · 正确答案{' '}
                    {JSON.stringify(question.reveal?.answer_json)}
                  </p>
                </li>
              ))}
            </ul>
          </CardContent>
        </Card>
      )}
    </div>
  )
}
