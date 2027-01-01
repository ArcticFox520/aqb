import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { Link } from 'react-router-dom'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Skeleton } from '@/components/ui/skeleton'
import { useAqbClient } from '@/lib/client-context'
import { learningKeys } from '@/features/learning/query-keys'
import { errorMessage, formatDateTime } from '@/features/learning/shared'

export function FavoritesPage() {
  const client = useAqbClient()
  const queryClient = useQueryClient()
  const [questionId, setQuestionId] = useState('')
  const [error, setError] = useState<string | null>(null)
  const query = useQuery({
    queryKey: learningKeys.favorites.list({ page: 1, page_size: 50 }),
    queryFn: () => client.favorites.list({ page: 1, page_size: 50 }),
  })
  const createMutation = useMutation({
    mutationFn: () => client.favorites.create({ question_id: questionId.trim(), note: null }),
    onSuccess: () => {
      setQuestionId('')
      setError(null)
      void queryClient.invalidateQueries({ queryKey: learningKeys.favorites.all })
    },
    onError: (value) => setError(errorMessage(value)),
  })
  const deleteMutation = useMutation({
    mutationFn: (id: string) => client.favorites.delete(id),
    onSuccess: () => void queryClient.invalidateQueries({ queryKey: learningKeys.favorites.all }),
    onError: (value) => setError(errorMessage(value)),
  })

  return (
    <div className="mx-auto flex max-w-4xl flex-col gap-4">
      <header className="space-y-1">
        <p className="text-[11px] font-medium tracking-[0.22em] text-muted-foreground uppercase">
          Learning
        </p>
        <h1 className="text-3xl font-semibold tracking-tight">收藏</h1>
        <p className="text-sm text-muted-foreground">
          只显示当前可见题目；题目不可见时收藏行保留但隐藏。
        </p>
      </header>
      <Card>
        <CardHeader>
          <CardTitle className="text-base">收藏题目</CardTitle>
          <CardDescription>输入可用题目 ID 添加收藏。</CardDescription>
        </CardHeader>
        <CardContent className="flex flex-wrap items-center gap-2">
          <Input
            aria-label="题目 ID"
            className="max-w-xs"
            value={questionId}
            onChange={(event) => setQuestionId(event.target.value)}
            placeholder="question id"
          />
          <Button
            disabled={createMutation.isPending || questionId.trim() === ''}
            onClick={() => createMutation.mutate()}
          >
            添加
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
          <CardTitle className="text-base">收藏列表</CardTitle>
          <CardDescription>收藏模式练习会取当前可见且收藏的题目。</CardDescription>
        </CardHeader>
        <CardContent>
          {query.isPending ? (
            <Skeleton className="h-20 w-full" />
          ) : query.isError ? (
            <p role="alert" className="text-sm text-destructive">
              无法加载收藏：{errorMessage(query.error)}
            </p>
          ) : query.data.items.length === 0 ? (
            <p className="text-sm text-muted-foreground">暂无收藏。</p>
          ) : (
            <ul className="space-y-2">
              {query.data.items.map((item) => (
                <li
                  key={item.id}
                  className="flex flex-wrap items-center justify-between gap-2 rounded-md border px-3 py-2"
                >
                  <div>
                    <p className="font-medium">{item.stem}</p>
                    <p className="text-xs text-muted-foreground">
                      {item.question_type} · {item.bank_id} · 收藏于{' '}
                      {formatDateTime(item.created_at)}
                      {item.note ? ` · ${item.note}` : ''}
                    </p>
                  </div>
                  <div className="flex items-center gap-2">
                    <Link className="text-xs underline" to={`/questions/${item.question_id}`}>
                      题目
                    </Link>
                    <Button
                      size="sm"
                      variant="outline"
                      disabled={deleteMutation.isPending}
                      onClick={() => deleteMutation.mutate(item.id)}
                    >
                      删除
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
