import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { RefreshCw } from 'lucide-react'
import { useState } from 'react'
import { Link } from 'react-router-dom'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Checkbox } from '@/components/ui/checkbox'
import { Skeleton } from '@/components/ui/skeleton'
import { useAqbClient } from '@/lib/client-context'
import { learningKeys } from '@/features/learning/query-keys'
import { errorMessage, formatDateTime } from '@/features/learning/shared'

const STATUS_OPTIONS = [
  ['', '全部'],
  ['queued', '排队中'],
  ['grading', '评分中'],
  ['pending_confirmation', '待确认'],
  ['confirmed', '已确认'],
  ['rejected', '已驳回'],
  ['failed', '失败'],
] as const

export function GradingPage() {
  const client = useAqbClient()
  const queryClient = useQueryClient()
  const [status, setStatus] = useState('')
  const [selected, setSelected] = useState<string[]>([])
  const [error, setError] = useState<string | null>(null)
  const filter = { status: status === '' ? null : status, page: 1, page_size: 50 }
  const gradingQuery = useQuery({
    queryKey: learningKeys.grading.list(filter),
    queryFn: () => client.grading.list(filter),
    refetchInterval: (query) => {
      const data = query.state.data
      if (!data) return false
      return data.items.some((item) => item.status === 'queued' || item.status === 'grading')
        ? 4000
        : false
    },
  })
  const batchMutation = useMutation({
    mutationFn: (ids: string[]) => client.grading.batchConfirm({ grading_ids: ids }),
    onSuccess: () => {
      setSelected([])
      void queryClient.invalidateQueries({ queryKey: learningKeys.grading.all })
    },
    onError: (value) => setError(errorMessage(value)),
  })
  const items = gradingQuery.data?.items ?? []

  return (
    <div className="mx-auto flex max-w-6xl flex-col gap-4">
      <header className="flex flex-wrap items-center justify-between gap-3">
        <div className="space-y-1">
          <p className="text-[11px] font-medium tracking-[0.22em] text-muted-foreground uppercase">
            Learning
          </p>
          <h1 className="text-3xl font-semibold tracking-tight">阅卷</h1>
          <p className="text-sm text-muted-foreground">
            AI 评分只产生待确认建议；确认、改分、驳回与重判都会留下审计与学习事件。
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <select
            aria-label="状态过滤"
            className="h-9 rounded-md border bg-background px-3 text-sm"
            value={status}
            onChange={(event) => setStatus(event.target.value)}
          >
            {STATUS_OPTIONS.map(([value, label]) => (
              <option key={value} value={value}>
                {label}
              </option>
            ))}
          </select>
          <Button variant="outline" size="sm" onClick={() => void gradingQuery.refetch()}>
            <RefreshCw data-icon="inline-start" />
            刷新
          </Button>
          <Button
            size="sm"
            disabled={selected.length === 0 || batchMutation.isPending}
            onClick={() => batchMutation.mutate(selected)}
          >
            批量确认（{selected.length}）
          </Button>
        </div>
      </header>
      {error && (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      )}
      <Card>
        <CardHeader>
          <CardTitle className="text-base">评分队列与当前记录</CardTitle>
          <CardDescription>
            进行中的答案以 queued/grading 显示；记录存在后才可进入详情。
          </CardDescription>
        </CardHeader>
        <CardContent>
          {gradingQuery.isPending ? (
            <Skeleton className="h-24 w-full" />
          ) : gradingQuery.isError ? (
            <p role="alert" className="text-sm text-destructive">
              无法加载评分列表：{errorMessage(gradingQuery.error)}
            </p>
          ) : items.length === 0 ? (
            <p className="text-sm text-muted-foreground">没有匹配的评分。</p>
          ) : (
            <ul className="space-y-2">
              {items.map((item) => (
                <li
                  key={item.grading_id ?? item.answer_id}
                  className="flex flex-wrap items-center justify-between gap-3 rounded-md border px-3 py-2"
                >
                  <div className="flex items-center gap-3">
                    {item.grading_id && item.status === 'pending_confirmation' && (
                      <Checkbox
                        checked={selected.includes(item.grading_id)}
                        onCheckedChange={(value) => {
                          setSelected((current) =>
                            value === true
                              ? [...new Set([...current, item.grading_id!])]
                              : current.filter((id) => id !== item.grading_id),
                          )
                        }}
                      />
                    )}
                    <div>
                      <p className="font-medium">
                        {item.question_id} · {item.session_type}
                      </p>
                      <p className="text-xs text-muted-foreground">
                        {item.method ?? '—'} ·{' '}
                        {formatDateTime(item.updated_at)}
                      </p>
                    </div>
                  </div>
                  <div className="flex flex-wrap items-center gap-2">
                    {item.raw_score !== null && (
                      <Badge variant="outline">原始分 {item.raw_score}</Badge>
                    )}
                    {item.final_score !== null && (
                      <Badge>最终分 {item.final_score}</Badge>
                    )}
                    <Badge variant={item.status === 'failed' ? 'destructive' : 'outline'}>
                      {item.status}
                    </Badge>
                    {item.grading_id ? (
                      <Link
                        className="inline-flex h-7 items-center rounded-md border px-2 text-xs"
                        to={`/grading/${item.grading_id}`}
                      >
                        详情
                      </Link>
                    ) : (
                      <span className="text-xs text-muted-foreground">评分中…</span>
                    )}
                  </div>
                </li>
              ))}
            </ul>
          )}
        </CardContent>
      </Card>
      <p className="text-xs text-muted-foreground">
        批量确认逐项独立事务；失败项不会回滚其他项。幂等键由操作自动生成。
      </p>
    </div>
  )
}
