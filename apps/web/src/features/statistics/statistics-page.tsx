import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import {
  Bar,
  BarChart,
  CartesianGrid,
  Legend,
  Line,
  LineChart,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from 'recharts'
import { useAqbClient } from '@/lib/client-context'
import { learningKeys } from '@/features/learning/query-keys'
import { errorMessage, formatDuration } from '@/features/learning/shared'

export function StatisticsPage() {
  const client = useAqbClient()
  const queryClient = useQueryClient()
  const [fromDate, setFromDate] = useState('')
  const [toDate, setToDate] = useState('')
  const [bankId, setBankId] = useState('')
  const [error, setError] = useState<string | null>(null)
  const query = {
    from_date: fromDate.trim() === '' ? null : fromDate.trim(),
    to_date: toDate.trim() === '' ? null : toDate.trim(),
    bank_id: bankId.trim() === '' ? null : bankId.trim(),
  }
  const overviewQuery = useQuery({
    queryKey: learningKeys.statistics.overview(query),
    queryFn: () => client.statistics.overview(query),
  })
  const trendsQuery = useQuery({
    queryKey: learningKeys.statistics.trends({ ...query, granularity: 'day' }),
    queryFn: () => client.statistics.trends({ ...query, granularity: 'day' }),
  })
  const kpQuery = useQuery({
    queryKey: learningKeys.statistics.knowledgePoints(query),
    queryFn: () => client.statistics.knowledgePoints(query),
  })
  const mistakesQuery = useQuery({
    queryKey: learningKeys.statistics.mistakes(query),
    queryFn: () => client.statistics.mistakes(query),
  })
  const rebuildMutation = useMutation({
    mutationFn: () => client.statistics.rebuild(),
    onSuccess: () => {
      setError(null)
      void queryClient.invalidateQueries({ queryKey: learningKeys.statistics.all })
    },
    onError: (value) => setError(errorMessage(value)),
  })
  const overview = overviewQuery.data
  return (
    <div className="mx-auto flex max-w-6xl flex-col gap-4">
      <header className="space-y-1">
        <p className="text-[11px] font-medium tracking-[0.22em] text-muted-foreground uppercase">
          Learning
        </p>
        <h1 className="text-3xl font-semibold tracking-tight">统计</h1>
        <p className="text-sm text-muted-foreground">
          只计入当前确认评分；每个会话每题取最新确认作答，另计尝试次数。
        </p>
      </header>
      <Card>
        <CardHeader>
          <CardTitle className="text-base">筛选</CardTitle>
          <CardDescription>日期格式 YYYY-MM-DD；题库过滤为实时计算。</CardDescription>
        </CardHeader>
        <CardContent className="flex flex-wrap items-end gap-2">
          <div className="space-y-1">
            <label className="text-xs text-muted-foreground" htmlFor="stats-from">
              开始日期
            </label>
            <Input
              id="stats-from"
              value={fromDate}
              onChange={(event) => setFromDate(event.target.value)}
              placeholder="2026-01-01"
            />
          </div>
          <div className="space-y-1">
            <label className="text-xs text-muted-foreground" htmlFor="stats-to">
              结束日期
            </label>
            <Input
              id="stats-to"
              value={toDate}
              onChange={(event) => setToDate(event.target.value)}
              placeholder="2026-01-31"
            />
          </div>
          <div className="space-y-1">
            <label className="text-xs text-muted-foreground" htmlFor="stats-bank">
              题库 ID
            </label>
            <Input
              id="stats-bank"
              value={bankId}
              onChange={(event) => setBankId(event.target.value)}
            />
          </div>
          <Button
            variant="outline"
            disabled={rebuildMutation.isPending}
            onClick={() => rebuildMutation.mutate()}
          >
            重建统计缓存
          </Button>
        </CardContent>
      </Card>
      {error && (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      )}
      {overviewQuery.isPending ? (
        <Skeleton className="h-32 w-full" />
      ) : overviewQuery.isError ? (
        <p role="alert" className="text-sm text-destructive">
          无法加载统计：{errorMessage(overviewQuery.error)}
        </p>
      ) : overview ? (
        <>
          <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
            <Card>
              <CardHeader>
                <CardDescription>确认作答</CardDescription>
                <CardTitle>{overview.answer_count}</CardTitle>
              </CardHeader>
            </Card>
            <Card>
              <CardHeader>
                <CardDescription>正确率</CardDescription>
                <CardTitle>{Math.round(overview.accuracy * 100)}%</CardTitle>
              </CardHeader>
            </Card>
            <Card>
              <CardHeader>
                <CardDescription>得分率</CardDescription>
                <CardTitle>{Math.round(overview.score_rate * 100)}%</CardTitle>
              </CardHeader>
            </Card>
            <Card>
              <CardHeader>
                <CardDescription>尝试次数</CardDescription>
                <CardTitle>{overview.attempt_count}</CardTitle>
              </CardHeader>
            </Card>
            <Card>
              <CardHeader>
                <CardDescription>练习会话</CardDescription>
                <CardTitle>{overview.practice_session_count}</CardTitle>
              </CardHeader>
            </Card>
            <Card>
              <CardHeader>
                <CardDescription>复习会话</CardDescription>
                <CardTitle>{overview.review_session_count}</CardTitle>
              </CardHeader>
            </Card>
            <Card>
              <CardHeader>
                <CardDescription>考试数</CardDescription>
                <CardTitle>{overview.exam_count}</CardTitle>
              </CardHeader>
            </Card>
            <Card>
              <CardHeader>
                <CardDescription>学习时长</CardDescription>
                <CardTitle>{formatDuration(overview.study_duration_ms)}</CardTitle>
              </CardHeader>
            </Card>
          </div>
          <div className="grid gap-4 lg:grid-cols-2">
            <Card>
              <CardHeader>
                <CardTitle className="text-base">题型分布</CardTitle>
              </CardHeader>
              <CardContent>
                {overview.by_type.length === 0 ? (
                  <p className="text-sm text-muted-foreground">暂无数据。</p>
                ) : (
                  <>
                    <div className="mb-3 h-56 w-full">
                      <ResponsiveContainer width="100%" height="100%">
                        <BarChart data={overview.by_type}>
                          <CartesianGrid strokeDasharray="3 3" />
                          <XAxis dataKey="key" />
                          <YAxis allowDecimals={false} />
                          <Tooltip />
                          <Bar dataKey="answer_count" name="确认作答" fill="#2563eb" />
                        </BarChart>
                      </ResponsiveContainer>
                    </div>
                    <ul className="space-y-1 text-sm">
                    {overview.by_type.map((item) => (
                      <li key={item.key} className="flex justify-between gap-2">
                        <span>{item.key}</span>
                        <span className="text-muted-foreground">
                          {item.answer_count} 题 · 正确率 {Math.round(item.accuracy * 100)}%
                        </span>
                      </li>
                    ))}
                    </ul>
                  </>
                )}
              </CardContent>
            </Card>
            <Card>
              <CardHeader>
                <CardTitle className="text-base">错题分布</CardTitle>
              </CardHeader>
              <CardContent className="text-sm">
                {mistakesQuery.data ? (
                  <p>
                    当前 {mistakesQuery.data.total} 题，未掌握 {mistakesQuery.data.unmastered}，已掌握{' '}
                    {mistakesQuery.data.mastered}
                  </p>
                ) : (
                  <p className="text-muted-foreground">加载中…</p>
                )}
              </CardContent>
            </Card>
          </div>
        </>
      ) : null}
      <Card>
        <CardHeader>
          <CardTitle className="text-base">每日趋势</CardTitle>
          <CardDescription>默认最近 30 天；按本地日期聚合。</CardDescription>
        </CardHeader>
        <CardContent>
          {trendsQuery.data ? (
            <>
              {trendsQuery.data.points.length > 0 && (
                <div className="mb-4 h-72 w-full">
                  <ResponsiveContainer width="100%" height="100%">
                    <LineChart data={trendsQuery.data.points}>
                      <CartesianGrid strokeDasharray="3 3" />
                      <XAxis dataKey="date" />
                      <YAxis allowDecimals={false} />
                      <Tooltip />
                      <Legend />
                      <Line
                        type="monotone"
                        dataKey="answer_count"
                        name="确认作答"
                        stroke="#2563eb"
                        dot={false}
                      />
                      <Line
                        type="monotone"
                        dataKey="correct_count"
                        name="正确"
                        stroke="#16a34a"
                        dot={false}
                      />
                      <Line
                        type="monotone"
                        dataKey="attempt_count"
                        name="尝试"
                        stroke="#9333ea"
                        dot={false}
                      />
                    </LineChart>
                  </ResponsiveContainer>
                </div>
              )}
              <div className="overflow-x-auto">
              <table className="w-full text-sm">
                <thead>
                  <tr className="border-b text-left text-muted-foreground">
                    <th className="py-1 pr-3">日期</th>
                    <th className="py-1 pr-3">作答</th>
                    <th className="py-1 pr-3">正确</th>
                    <th className="py-1 pr-3">尝试</th>
                    <th className="py-1 pr-3">练习</th>
                    <th className="py-1 pr-3">复习</th>
                    <th className="py-1">考试</th>
                  </tr>
                </thead>
                <tbody>
                  {trendsQuery.data.points.map((point) => (
                    <tr key={point.date} className="border-b last:border-0">
                      <td className="py-1 pr-3">{point.date}</td>
                      <td className="py-1 pr-3">{point.answer_count}</td>
                      <td className="py-1 pr-3">{point.correct_count}</td>
                      <td className="py-1 pr-3">{point.attempt_count}</td>
                      <td className="py-1 pr-3">{point.practice_session_count}</td>
                      <td className="py-1 pr-3">{point.review_session_count}</td>
                      <td className="py-1">{point.exam_count}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
              </div>
            </>
          ) : (
            <p className="text-sm text-muted-foreground">加载中…</p>
          )}
        </CardContent>
      </Card>
      <Card>
        <CardHeader>
          <CardTitle className="text-base">知识点分布</CardTitle>
        </CardHeader>
        <CardContent>
          {kpQuery.data && kpQuery.data.items.length > 0 ? (
            <>
              <div className="mb-4 h-56 w-full">
                <ResponsiveContainer width="100%" height="100%">
                  <BarChart data={kpQuery.data.items}>
                    <CartesianGrid strokeDasharray="3 3" />
                    <XAxis dataKey="label" />
                    <YAxis allowDecimals={false} />
                    <Tooltip />
                    <Bar dataKey="answer_count" name="确认作答" fill="#0ea5e9" />
                  </BarChart>
                </ResponsiveContainer>
              </div>
              <ul className="space-y-1 text-sm">
              {kpQuery.data.items.map((item) => (
                <li key={item.key} className="flex justify-between gap-2">
                  <span>{item.label ?? item.key}</span>
                  <span className="text-muted-foreground">
                    {item.answer_count} 题 · 正确率 {Math.round(item.accuracy * 100)}%
                  </span>
                </li>
              ))}
              </ul>
            </>
          ) : (
            <p className="text-sm text-muted-foreground">暂无知识点统计。</p>
          )}
        </CardContent>
      </Card>
    </div>
  )
}
