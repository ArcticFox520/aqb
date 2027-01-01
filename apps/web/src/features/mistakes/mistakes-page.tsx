import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { Link } from 'react-router-dom'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import { useAqbClient } from '@/lib/client-context'
import { learningKeys } from '@/features/learning/query-keys'
import { errorMessage, formatDateTime } from '@/features/learning/shared'

export function MistakesPage() {
  const client = useAqbClient()
  const queryClient = useQueryClient()
  const [mastered, setMastered] = useState('all')
  const [notes, setNotes] = useState<Record<string, string>>({})
  const [error, setError] = useState<string | null>(null)
  const filter = {
    mastered: mastered === 'all' ? null : mastered === 'mastered',
    page: 1,
    page_size: 50,
  }
  const query = useQuery({
    queryKey: learningKeys.mistakes.list(filter),
    queryFn: () => client.mistakes.list(filter),
  })
  const updateMutation = useMutation({
    mutationFn: ({
      id,
      mastered: value,
      note,
    }: {
      id: string
      mastered?: boolean
      note?: string
    }) => client.mistakes.update(id, { mastered: value, note }),
    onSuccess: () => {
      setError(null)
      void queryClient.invalidateQueries({ queryKey: learningKeys.mistakes.all })
    },
    onError: (value) => setError(errorMessage(value)),
  })

  return (
    <div className="mx-auto flex max-w-5xl flex-col gap-4">
      <header className="space-y-1">
        <p className="text-[11px] font-medium tracking-[0.22em] text-muted-foreground uppercase">
          Learning
        </p>
        <h1 className="text-3xl font-semibold tracking-tight">错题</h1>
        <p className="text-sm text-muted-foreground">
          错题由当前确认未满分评分聚合；答对不会自动移除，改分重算按当前记录重算。
        </p>
      </header>
      <div className="flex items-center gap-2">
        <select
          aria-label="掌握状态"
          className="h-9 rounded-md border bg-background px-3 text-sm"
          value={mastered}
          onChange={(event) => setMastered(event.target.value)}
        >
          <option value="all">全部</option>
          <option value="unmastered">未掌握</option>
          <option value="mastered">已掌握</option>
        </select>
      </div>
      {error && (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      )}
      <Card>
        <CardHeader>
          <CardTitle className="text-base">错题聚合</CardTitle>
          <CardDescription>当前错题分布与人工备注。</CardDescription>
        </CardHeader>
        <CardContent>
          {query.isPending ? (
            <Skeleton className="h-24 w-full" />
          ) : query.isError ? (
            <p role="alert" className="text-sm text-destructive">
              无法加载错题：{errorMessage(query.error)}
            </p>
          ) : query.data.items.length === 0 ? (
            <p className="text-sm text-muted-foreground">暂无错题。</p>
          ) : (
            <ul className="space-y-3">
              {query.data.items.map((item) => (
                <li key={item.id} className="space-y-2 rounded-md border p-3">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div>
                      <p className="font-medium">{item.stem}</p>
                      <p className="text-xs text-muted-foreground">
                        {item.question_type} · {item.bank_id} · 错 {item.wrong_count} 次 · 最近{' '}
                        {formatDateTime(item.last_wrong_at)}
                      </p>
                    </div>
                    <div className="flex items-center gap-2">
                      <Badge variant={item.mastered ? 'default' : 'outline'}>
                        {item.mastered ? '已掌握' : '未掌握'}
                      </Badge>
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={updateMutation.isPending}
                        onClick={() =>
                          updateMutation.mutate({
                            id: item.id,
                            mastered: !item.mastered,
                          })
                        }
                      >
                        {item.mastered ? '取消掌握' : '标记掌握'}
                      </Button>
                      <Link className="text-xs underline" to={`/questions/${item.question_id}`}>
                        题目
                      </Link>
                    </div>
                  </div>
                  <div className="flex flex-wrap items-center gap-2">
                    <Input
                      aria-label={`备注 ${item.id}`}
                      className="max-w-md"
                      value={notes[item.id] ?? item.user_note ?? ''}
                      onChange={(event) =>
                        setNotes((current) => ({ ...current, [item.id]: event.target.value }))
                      }
                      placeholder="备注"
                    />
                    <Button
                      size="sm"
                      disabled={updateMutation.isPending}
                      onClick={() =>
                        updateMutation.mutate({
                          id: item.id,
                          note: notes[item.id] ?? item.user_note ?? '',
                        })
                      }
                    >
                      保存备注
                    </Button>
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
