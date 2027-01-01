import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Plus, RefreshCw } from 'lucide-react'
import { useState } from 'react'
import { Link, useNavigate } from 'react-router-dom'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Skeleton } from '@/components/ui/skeleton'
import { useAqbClient } from '@/lib/client-context'
import { learningKeys } from '@/features/learning/query-keys'
import { errorMessage, formatDateTime, newIdempotencyKey } from '@/features/learning/shared'

const MODES = [
  ['sequential', '顺序'],
  ['random', '随机'],
  ['knowledge', '知识点'],
  ['difficulty', '难度'],
  ['type', '题型'],
  ['wrong', '错题'],
  ['favorite', '收藏'],
  ['custom', '自定义'],
] as const

export function PracticePage() {
  const client = useAqbClient()
  const navigate = useNavigate()
  const queryClient = useQueryClient()
  const sessionsQuery = useQuery({
    queryKey: learningKeys.practice.list({ page: 1, page_size: 20 }),
    queryFn: () => client.practice.listSessions({ page: 1, page_size: 20 }),
  })
  const [mode, setMode] = useState('sequential')
  const [count, setCount] = useState(10)
  const [title, setTitle] = useState('')
  const [bankId, setBankId] = useState('')
  const [categoryIds, setCategoryIds] = useState('')
  const [knowledgePointIds, setKnowledgePointIds] = useState('')
  const [types, setTypes] = useState('')
  const [difficulties, setDifficulties] = useState('')
  const [questionIds, setQuestionIds] = useState('')
  const [seed, setSeed] = useState('')
  const [previewText, setPreviewText] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)

  function splitList(value: string) {
    return value
      .split(',')
      .map((item) => item.trim())
      .filter((item) => item !== '')
  }

  function parseSeed(): number | null {
    const trimmed = seed.trim()
    if (trimmed === '') return null
    const value = Number(trimmed)
    return Number.isFinite(value) && value >= 0 ? value : null
  }

  function selection(seedOverride?: number | null) {
    return {
      mode,
      bank_id: bankId.trim() === '' ? null : bankId.trim(),
      category_ids: splitList(categoryIds),
      knowledge_point_ids: splitList(knowledgePointIds),
      types: splitList(types),
      difficulties: splitList(difficulties),
      count,
      question_ids: splitList(questionIds),
      random_seed: seedOverride ?? parseSeed(),
    }
  }

  const previewMutation = useMutation({
    mutationFn: () => client.practice.preview(selection()),
    onSuccess: (result) => {
      setError(null)
      if (result.random_seed !== null) {
        setSeed(String(result.random_seed))
      }
      setPreviewText(
        `可用 ${result.available}，请求 ${result.requested}，将选中 ${result.selected_count} 题` +
          (result.missing_question_ids.length > 0
            ? `；缺失：${result.missing_question_ids.join('、')}`
            : ''),
      )
    },
    onError: (value) => setError(errorMessage(value)),
  })

  const createMutation = useMutation({
    mutationFn: () =>
      client.practice.create(
        {
          ...selection(),
          title: title.trim() === '' ? null : title.trim(),
        },
        newIdempotencyKey(),
      ),
    onSuccess: (result) => {
      void queryClient.invalidateQueries({ queryKey: learningKeys.practice.all })
      navigate(`/practice/sessions/${result.session.id}`)
    },
    onError: (value) => setError(errorMessage(value)),
  })

  return (
    <div className="mx-auto flex max-w-6xl flex-col gap-6">
      <header className="flex items-center justify-between gap-3">
        <div className="space-y-1">
          <p className="text-[11px] font-medium tracking-[0.22em] text-muted-foreground uppercase">
            Learning
          </p>
          <h1 className="text-3xl font-semibold tracking-tight">练习</h1>
          <p className="text-sm text-muted-foreground">
            八种模式、固定快照、草稿与提交；所有成绩来自正式确认评分。
          </p>
        </div>
        <Button variant="outline" size="sm" onClick={() => void sessionsQuery.refetch()}>
          <RefreshCw data-icon="inline-start" />
          刷新
        </Button>
      </header>

      <div className="grid gap-4 lg:grid-cols-2">
        <Card>
          <CardHeader>
            <CardTitle>创建练习</CardTitle>
            <CardDescription>选择模式与范围，先预览再创建。</CardDescription>
          </CardHeader>
          <CardContent className="space-y-3">
            <div className="grid gap-2 sm:grid-cols-2">
              <div className="space-y-1">
                <Label htmlFor="practice-mode">模式</Label>
                <select
                  id="practice-mode"
                  className="h-9 w-full rounded-md border bg-background px-3 text-sm"
                  value={mode}
                  onChange={(event) => setMode(event.target.value)}
                >
                  {MODES.map(([value, label]) => (
                    <option key={value} value={value}>
                      {label}
                    </option>
                  ))}
                </select>
              </div>
              <div className="space-y-1">
                <Label htmlFor="practice-count">题目数量</Label>
                <Input
                  id="practice-count"
                  type="number"
                  min={1}
                  max={500}
                  value={count}
                  onChange={(event) => setCount(Number(event.target.value) || 1)}
                />
              </div>
            </div>
            <div className="space-y-1">
              <Label htmlFor="practice-bank">题库 ID（可选）</Label>
              <Input
                id="practice-bank"
                value={bankId}
                onChange={(event) => setBankId(event.target.value)}
                placeholder="留空则不限题库"
              />
            </div>
            <div className="grid gap-2 sm:grid-cols-2">
              <div className="space-y-1">
                <Label htmlFor="practice-categories">分类 ID（逗号分隔）</Label>
                <Input
                  id="practice-categories"
                  value={categoryIds}
                  onChange={(event) => setCategoryIds(event.target.value)}
                  placeholder="可选"
                />
              </div>
              <div className="space-y-1">
                <Label htmlFor="practice-knowledge">知识点 ID（逗号分隔）</Label>
                <Input
                  id="practice-knowledge"
                  value={knowledgePointIds}
                  onChange={(event) => setKnowledgePointIds(event.target.value)}
                  placeholder="knowledge 模式必填"
                />
              </div>
              <div className="space-y-1">
                <Label htmlFor="practice-types">题型（逗号分隔）</Label>
                <Input
                  id="practice-types"
                  value={types}
                  onChange={(event) => setTypes(event.target.value)}
                  placeholder="如 single_choice,short_answer"
                />
              </div>
              <div className="space-y-1">
                <Label htmlFor="practice-difficulties">难度（逗号分隔）</Label>
                <Input
                  id="practice-difficulties"
                  value={difficulties}
                  onChange={(event) => setDifficulties(event.target.value)}
                  placeholder="easy,medium,hard"
                />
              </div>
            </div>
            <div className="space-y-1">
              <Label htmlFor="practice-custom">自定义题目 ID（逗号分隔）</Label>
              <Input
                id="practice-custom"
                value={questionIds}
                onChange={(event) => setQuestionIds(event.target.value)}
                placeholder="custom 模式必填"
              />
            </div>
            <div className="space-y-1">
              <Label htmlFor="practice-seed">随机种子（可选）</Label>
              <Input
                id="practice-seed"
                value={seed}
                onChange={(event) => setSeed(event.target.value)}
                placeholder="预览后会自动填入，创建时复用同一随机种子"
              />
            </div>
            <div className="space-y-1">
              <Label htmlFor="practice-title">标题（可选）</Label>
              <Input
                id="practice-title"
                value={title}
                onChange={(event) => setTitle(event.target.value)}
              />
            </div>
            {error && (
              <p role="alert" className="text-sm text-destructive">
                {error}
              </p>
            )}
            {previewText && <p className="text-sm text-muted-foreground">{previewText}</p>}
            <div className="flex flex-wrap gap-2">
              <Button
                variant="outline"
                disabled={previewMutation.isPending}
                onClick={() => previewMutation.mutate()}
              >
                预览
              </Button>
              <Button
                disabled={createMutation.isPending}
                onClick={() => createMutation.mutate()}
              >
                <Plus data-icon="inline-start" />
                创建并开始
              </Button>
            </div>
          </CardContent>
        </Card>

        <Card>
          <CardHeader>
            <CardTitle>最近会话</CardTitle>
            <CardDescription>继续未完成的会话或查看已提交结果。</CardDescription>
          </CardHeader>
          <CardContent>
            {sessionsQuery.isPending ? (
              <Skeleton className="h-24 w-full" />
            ) : sessionsQuery.isError ? (
              <p role="alert" className="text-sm text-destructive">
                无法加载会话：{errorMessage(sessionsQuery.error)}
              </p>
            ) : sessionsQuery.data.items.length === 0 ? (
              <p className="text-sm text-muted-foreground">还没有练习会话。</p>
            ) : (
              <ul className="space-y-2">
                {sessionsQuery.data.items.map((session) => (
                  <li
                    key={session.id}
                    className="flex items-center justify-between gap-3 rounded-md border px-3 py-2"
                  >
                    <div className="min-w-0">
                      <Link
                        className="font-medium hover:underline"
                        to={`/practice/sessions/${session.id}`}
                      >
                        {session.title || session.mode}
                      </Link>
                      <p className="text-xs text-muted-foreground">
                        {session.session_type} · {session.status} ·{' '}
                        {formatDateTime(session.started_at)}
                      </p>
                    </div>
                    <div className="flex items-center gap-2">
                      <Badge variant="outline">
                        确认 {session.summary.confirmed_count}/{session.question_count}
                      </Badge>
                    </div>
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
