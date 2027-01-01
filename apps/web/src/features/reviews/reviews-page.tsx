import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { useNavigate } from 'react-router-dom'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import { useAqbClient } from '@/lib/client-context'
import { learningKeys } from '@/features/learning/query-keys'
import { errorMessage, formatDateTime, newIdempotencyKey } from '@/features/learning/shared'

export function ReviewsPage() {
  const client = useAqbClient()
  const queryClient = useQueryClient()
  const navigate = useNavigate()
  const [questionIds, setQuestionIds] = useState('')
  const [error, setError] = useState<string | null>(null)
  const summaryQuery = useQuery({
    queryKey: learningKeys.reviews.summary,
    queryFn: () => client.reviews.summary(),
  })
  const listQuery = useQuery({
    queryKey: learningKeys.reviews.list({ page: 1, page_size: 50 }),
    queryFn: () => client.reviews.list({ page: 1, page_size: 50 }),
  })
  function refresh() {
    void queryClient.invalidateQueries({ queryKey: learningKeys.reviews.all })
  }
  const actionMutation = useMutation({
    mutationFn: ({ id, action }: { id: string; action: 'pause' | 'resume' | 'master' | 'reopen' }) =>
      client.reviews[action](id),
    onSuccess: () => {
      setError(null)
      refresh()
    },
    onError: (value) => setError(errorMessage(value)),
  })
  const dueMutation = useMutation({
    mutationFn: () =>
      client.reviews.createSession(
        { mode: 'due', limit: 20, include_overdue: true },
        newIdempotencyKey(),
      ),
    onSuccess: (result) => {
      refresh()
      navigate(`/practice/sessions/${result.session.id}`)
    },
    onError: (value) => setError(errorMessage(value)),
  })
  const manualMutation = useMutation({
    mutationFn: () =>
      client.reviews.createSession(
        {
          mode: 'manual',
          question_ids: questionIds
            .split(',')
            .map((value) => value.trim())
            .filter((value) => value !== ''),
          limit: 20,
          include_overdue: true,
        },
        newIdempotencyKey(),
      ),
    onSuccess: (result) => {
      refresh()
      navigate(`/practice/sessions/${result.session.id}`)
    },
    onError: (value) => setError(errorMessage(value)),
  })
  const summary = summaryQuery.data

  return (
    <div className="mx-auto flex max-w-5xl flex-col gap-4">
      <header className="space-y-1">
        <p className="text-[11px] font-medium tracking-[0.22em] text-muted-foreground uppercase">
          Learning
        </p>
        <h1 className="text-3xl font-semibold tracking-tight">复习</h1>
        <p className="text-sm text-muted-foreground">
          SM-2 参数固定；到期包含 mastered 未暂停记录，人工掌握不会形成死锁。
        </p>
      </header>
      {summary && (
        <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
          <Card>
            <CardHeader>
              <CardDescription>当前到期</CardDescription>
              <CardTitle>{summary.due_now}</CardTitle>
            </CardHeader>
          </Card>
          <Card>
            <CardHeader>
              <CardDescription>今日到期</CardDescription>
              <CardTitle>{summary.due_today}</CardTitle>
            </CardHeader>
          </Card>
          <Card>
            <CardHeader>
              <CardDescription>已逾期</CardDescription>
              <CardTitle>{summary.overdue}</CardTitle>
            </CardHeader>
          </Card>
          <Card>
            <CardHeader>
              <CardDescription>暂停 / 掌握</CardDescription>
              <CardTitle>
                {summary.paused_count} / {summary.mastered_count}
              </CardTitle>
            </CardHeader>
          </Card>
        </div>
      )}
      <Card>
        <CardHeader>
          <CardTitle className="text-base">开始复习会话</CardTitle>
          <CardDescription>
            到期复习选择当前到期项；手动复习需提供题目 ID。
          </CardDescription>
        </CardHeader>
        <CardContent className="flex flex-wrap items-center gap-2">
          <Button
            disabled={dueMutation.isPending}
            onClick={() => dueMutation.mutate()}
          >
            开始到期复习
          </Button>
          <Input
            aria-label="手动复习题目 ID"
            className="max-w-xs"
            value={questionIds}
            onChange={(event) => setQuestionIds(event.target.value)}
            placeholder="题目 ID（逗号分隔）"
          />
          <Button
            variant="outline"
            disabled={manualMutation.isPending || questionIds.trim() === ''}
            onClick={() => manualMutation.mutate()}
          >
            开始手动复习
          </Button>
        </CardContent>
      </Card>
      {error && (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      )}
      <Card>
        <CardHeader>
          <CardTitle className="text-base">复习调度</CardTitle>
          <CardDescription>
            只读参数：初始 1 天，ease 2.5，最低 1.3，掌握阈值 21 天；考试纳入：
            {summary?.include_exams ? '是' : '否'}。
          </CardDescription>
        </CardHeader>
        <CardContent>
          {listQuery.isPending ? (
            <Skeleton className="h-24 w-full" />
          ) : listQuery.isError ? (
            <p role="alert" className="text-sm text-destructive">
              无法加载复习：{errorMessage(listQuery.error)}
            </p>
          ) : listQuery.data.items.length === 0 ? (
            <p className="text-sm text-muted-foreground">暂无复习调度。</p>
          ) : (
            <ul className="space-y-2">
              {listQuery.data.items.map((item) => (
                <li
                  key={item.id}
                  className="flex flex-wrap items-center justify-between gap-2 rounded-md border px-3 py-2"
                >
                  <div>
                    <p className="font-medium">{item.stem}</p>
                    <p className="text-xs text-muted-foreground">
                      {item.question_type} · 到期 {formatDateTime(item.due_at)} · 间隔{' '}
                      {item.interval_days} 天 · ease {item.ease_factor}
                    </p>
                  </div>
                  <div className="flex flex-wrap items-center gap-2">
                    <Badge variant="outline">{item.status}</Badge>
                    {item.manual_mastered && <Badge>人工掌握</Badge>}
                    {item.status !== 'paused' && (
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={actionMutation.isPending}
                        onClick={() => actionMutation.mutate({ id: item.id, action: 'pause' })}
                      >
                        暂停
                      </Button>
                    )}
                    {item.status === 'paused' && (
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={actionMutation.isPending}
                        onClick={() => actionMutation.mutate({ id: item.id, action: 'resume' })}
                      >
                        恢复
                      </Button>
                    )}
                    {['active', 'mastered'].includes(item.status) && (
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={actionMutation.isPending}
                        onClick={() => actionMutation.mutate({ id: item.id, action: 'master' })}
                      >
                        标记掌握
                      </Button>
                    )}
                    {item.status === 'mastered' && (
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={actionMutation.isPending}
                        onClick={() => actionMutation.mutate({ id: item.id, action: 'reopen' })}
                      >
                        重新学习
                      </Button>
                    )}
                  </div>
                </li>
              ))}
            </ul>
          )}
        </CardContent>
      </Card>
    </div>
  )
}
