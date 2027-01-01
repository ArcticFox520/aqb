import type { ReactNode } from 'react'
import { AlertTriangle, RefreshCw, SearchX } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'

interface QueryStateProps {
  isLoading?: boolean
  isError?: boolean
  error?: unknown
  isEmpty?: boolean
  errorTitle?: string
  emptyTitle?: string
  emptyDescription?: string
  onRetry?: () => void
  children: ReactNode
}

function errorMessage(error: unknown): string {
  if (error instanceof Error && error.message.trim() !== '') {
    return error.message
  }
  if (typeof error === 'string' && error.trim() !== '') {
    return error
  }
  return '请稍后重试'
}

export function QueryState({
  isLoading = false,
  isError = false,
  error,
  isEmpty = false,
  errorTitle = '加载失败',
  emptyTitle = '暂无数据',
  emptyDescription,
  onRetry,
  children,
}: QueryStateProps) {
  if (isLoading) {
    return (
      <div
        role="status"
        aria-label="加载中"
        className="flex flex-col gap-3 rounded-xl border p-6"
      >
        <Skeleton className="h-5 w-40" />
        <Skeleton className="h-4 w-full max-w-xl" />
        <Skeleton className="h-4 w-2/3 max-w-md" />
        <span className="sr-only">加载中…</span>
      </div>
    )
  }

  if (isError) {
    return (
      <div
        role="alert"
        className="flex flex-col items-start gap-3 rounded-xl border border-destructive/30 bg-destructive/5 p-6"
      >
        <div className="flex items-center gap-2 text-destructive">
          <AlertTriangle className="size-4" />
          <p className="font-medium">{errorTitle}</p>
        </div>
        <p className="text-sm text-muted-foreground">{errorMessage(error)}</p>
        {onRetry ? (
          <Button variant="outline" size="sm" onClick={onRetry}>
            <RefreshCw data-icon="inline-start" />
            重试
          </Button>
        ) : null}
      </div>
    )
  }

  if (isEmpty) {
    return (
      <div className="flex flex-col items-center justify-center gap-2 rounded-xl border border-dashed px-6 py-12 text-center">
        <SearchX className="size-6 text-muted-foreground" />
        <p className="font-medium">{emptyTitle}</p>
        {emptyDescription ? (
          <p className="max-w-md text-sm text-muted-foreground">
            {emptyDescription}
          </p>
        ) : null}
      </div>
    )
  }

  return <>{children}</>
}
