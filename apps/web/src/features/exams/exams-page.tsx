import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { Link, useNavigate } from 'react-router-dom'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Checkbox } from '@/components/ui/checkbox'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Skeleton } from '@/components/ui/skeleton'
import { useAqbClient } from '@/lib/client-context'
import { learningKeys } from '@/features/learning/query-keys'
import { errorMessage, formatDateTime, newIdempotencyKey } from '@/features/learning/shared'

export function ExamsPage() {
  const client = useAqbClient()
  const queryClient = useQueryClient()
  const navigate = useNavigate()
  const [title, setTitle] = useState('')
  const [duration, setDuration] = useState(60)
  const [questions, setQuestions] = useState('')
  const [publish, setPublish] = useState(true)
  const [assembly, setAssembly] = useState('manual')
  const [groupCount, setGroupCount] = useState(5)
  const [scoreEach, setScoreEach] = useState(2)
  const [seed, setSeed] = useState('')
  const [error, setError] = useState<string | null>(null)
  const query = useQuery({
    queryKey: learningKeys.exams.list({ page: 1, page_size: 50 }),
    queryFn: () => client.exams.list({ page: 1, page_size: 50 }),
  })
  const createMutation = useMutation({
    mutationFn: () => {
      const manual = questions
        .split(',')
        .map((item) => item.trim())
        .filter((item) => item !== '')
        .map((item) => {
          const [id, score] = item.split(':')
          return { question_id: id.trim(), score: Number(score) || 5 }
        })
      return client.exams.create(
        {
          title: title.trim(),
          description: null,
          duration_minutes: duration,
          publish,
          questions: assembly === 'manual' ? manual : [],
          groups:
            assembly === 'random'
              ? [{ count: groupCount, score_each: scoreEach, types: ['single_choice'] }]
              : [],
          random_seed: seed.trim() === '' ? null : Number(seed),
        },
        newIdempotencyKey(),
      )
    },
    onSuccess: (result) => {
      void queryClient.invalidateQueries({ queryKey: learningKeys.exams.all })
      navigate(`/exams/${result.exam.id}`)
    },
    onError: (value) => setError(errorMessage(value)),
  })

  return (
    <div className="mx-auto flex max-w-6xl flex-col gap-5">
      <header className="space-y-1">
        <p className="text-[11px] font-medium tracking-[0.22em] text-muted-foreground uppercase">
          Learning
        </p>
        <h1 className="text-3xl font-semibold tracking-tight">考试</h1>
        <p className="text-sm text-muted-foreground">
          手工或随机组卷；开始后固定快照与截止时间；结果仅在全部当前确认后揭晓。
        </p>
      </header>
      <div className="grid gap-4 lg:grid-cols-2">
        <Card>
          <CardHeader>
            <CardTitle className="text-base">新建试卷</CardTitle>
            <CardDescription>手工题目格式：question_id:score，逗号分隔。</CardDescription>
          </CardHeader>
          <CardContent className="space-y-3">
            <div className="space-y-1">
              <Label htmlFor="exam-title">标题</Label>
              <Input
                id="exam-title"
                value={title}
                onChange={(event) => setTitle(event.target.value)}
              />
            </div>
            <div className="grid gap-2 sm:grid-cols-2">
              <div className="space-y-1">
                <Label htmlFor="exam-duration">时长（分钟）</Label>
                <Input
                  id="exam-duration"
                  type="number"
                  min={1}
                  max={1440}
                  value={duration}
                  onChange={(event) => setDuration(Number(event.target.value) || 60)}
                />
              </div>
              <div className="space-y-1">
                <Label htmlFor="exam-assembly">组卷方式</Label>
                <select
                  id="exam-assembly"
                  className="h-9 w-full rounded-md border bg-background px-3 text-sm"
                  value={assembly}
                  onChange={(event) => setAssembly(event.target.value)}
                >
                  <option value="manual">手工</option>
                  <option value="random">随机</option>
                </select>
              </div>
            </div>
            {assembly === 'manual' ? (
              <div className="space-y-1">
                <Label htmlFor="exam-questions">题目与分值</Label>
                <Input
                  id="exam-questions"
                  value={questions}
                  onChange={(event) => setQuestions(event.target.value)}
                  placeholder="q1:5,q2:2"
                />
              </div>
            ) : (
              <div className="grid gap-2 sm:grid-cols-3">
                <div className="space-y-1">
                  <Label htmlFor="exam-count">题目数量</Label>
                  <Input
                    id="exam-count"
                    type="number"
                    min={1}
                    value={groupCount}
                    onChange={(event) => setGroupCount(Number(event.target.value) || 1)}
                  />
                </div>
                <div className="space-y-1">
                  <Label htmlFor="exam-each">每题分值</Label>
                  <Input
                    id="exam-each"
                    type="number"
                    min={0.1}
                    step="0.1"
                    value={scoreEach}
                    onChange={(event) => setScoreEach(Number(event.target.value) || 1)}
                  />
                </div>
                <div className="space-y-1">
                  <Label htmlFor="exam-seed">随机种子</Label>
                  <Input
                    id="exam-seed"
                    value={seed}
                    onChange={(event) => setSeed(event.target.value)}
                    placeholder="可选"
                  />
                </div>
              </div>
            )}
            <label className="inline-flex items-center gap-2 text-sm">
              <Checkbox
                checked={publish}
                onCheckedChange={(value) => setPublish(value === true)}
              />
              创建后立即发布
            </label>
            {error && (
              <p role="alert" className="text-sm text-destructive">
                {error}
              </p>
            )}
            <Button
              disabled={createMutation.isPending || title.trim() === ''}
              onClick={() => createMutation.mutate()}
            >
              创建试卷
            </Button>
          </CardContent>
        </Card>
        <Card>
          <CardHeader>
            <CardTitle className="text-base">试卷列表</CardTitle>
            <CardDescription>默认隐藏归档试卷。</CardDescription>
          </CardHeader>
          <CardContent>
            {query.isPending ? (
              <Skeleton className="h-24 w-full" />
            ) : query.isError ? (
              <p role="alert" className="text-sm text-destructive">
                无法加载试卷：{errorMessage(query.error)}
              </p>
            ) : query.data.items.length === 0 ? (
              <p className="text-sm text-muted-foreground">暂无试卷。</p>
            ) : (
              <ul className="space-y-2">
                {query.data.items.map((exam) => (
                  <li
                    key={exam.id}
                    className="flex flex-wrap items-center justify-between gap-2 rounded-md border px-3 py-2"
                  >
                    <div>
                      <Link className="font-medium hover:underline" to={`/exams/${exam.id}`}>
                        {exam.title}
                      </Link>
                      <p className="text-xs text-muted-foreground">
                        {exam.assembly_mode} · {exam.question_count} 题 · {exam.total_score} 分 ·{' '}
                        {exam.duration_minutes} 分钟 · {formatDateTime(exam.created_at)}
                      </p>
                    </div>
                    <Badge variant="outline">{exam.status}</Badge>
                  </li>
                ))}
              </ul>
            )}
          </CardContent>
        </Card>
      </div>
    </div>
  )
}
