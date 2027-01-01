import { useState } from 'react'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { QueryState } from '@/components/query-state'
import type {
  AiModel,
  AiProvider,
  AiUsageFilter,
  AiUsageStatus,
} from '@/lib/contracts/ai'
import { useUsage } from './content-hooks'
import { AI_USAGE_STATUS_LABELS } from './labels'

const DEFAULT_FILTER: AiUsageFilter = {
  page: 1,
  page_size: 20,
}

const statusOptions: Array<[AiUsageStatus | '', string]> = [
  ['', '全部状态'],
  ['success', '成功'],
  ['error', '错误'],
  ['timeout', '超时'],
  ['cancelled', '已取消'],
]

const selectClassName =
  'h-8 w-full rounded-lg border border-input bg-transparent px-2.5 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 disabled:cursor-not-allowed disabled:opacity-50 dark:bg-input/30'

function formatTime(value: number): string {
  if (!value) {
    return '—'
  }
  return new Date(value).toLocaleString('zh-CN', { hour12: false })
}

function statusVariant(status: AiUsageStatus) {
  if (status === 'success') {
    return 'default' as const
  }
  if (status === 'error') {
    return 'destructive' as const
  }
  return 'outline' as const
}

interface UsageSectionProps {
  providers: AiProvider[]
  models: AiModel[]
}

export function UsageSection({ providers, models }: UsageSectionProps) {
  const [filter, setFilter] = useState<AiUsageFilter>(() => ({
    ...DEFAULT_FILTER,
  }))
  const usageQuery = useUsage(filter)
  const items = usageQuery.data?.items ?? []
  const total = usageQuery.data?.total ?? 0
  const page = filter.page ?? 1
  const pageSize = filter.page_size ?? 20
  const pageCount = Math.max(1, Math.ceil(total / pageSize))
  const modelOptions =
    filter.provider_id !== undefined && filter.provider_id !== null
      ? models.filter((model) => model.provider_id === filter.provider_id)
      : models

  function updateFilter(patch: Partial<AiUsageFilter>) {
    setFilter((previous) => ({ ...previous, ...patch, page: 1 }))
  }

  return (
    <section aria-label="用量记录" className="flex flex-col gap-3">
      <div className="space-y-1">
        <h2 className="text-xl font-semibold tracking-tight">用量记录</h2>
        <p className="text-sm text-muted-foreground">
          记录每次 AI HTTP 尝试的模型、状态、延迟与 token 用量；不包含 API Key
          与完整 prompt。
        </p>
      </div>

      <section
        aria-label="用量筛选"
        className="grid gap-3 rounded-xl border bg-card p-4 md:grid-cols-2 xl:grid-cols-5"
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="usage-filter-provider">服务商</Label>
          <select
            id="usage-filter-provider"
            className={selectClassName}
            value={filter.provider_id ?? ''}
            onChange={(event) =>
              setFilter((previous) => ({
                ...previous,
                provider_id:
                  event.target.value === ''
                    ? undefined
                    : event.target.value,
                model_id: undefined,
                page: 1,
              }))
            }
          >
            <option value="">全部服务商</option>
            {providers.map((provider) => (
              <option key={provider.id} value={provider.id}>
                {provider.name}
              </option>
            ))}
          </select>
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="usage-filter-model">模型</Label>
          <select
            id="usage-filter-model"
            className={selectClassName}
            value={filter.model_id ?? ''}
            onChange={(event) =>
              updateFilter({
                model_id:
                  event.target.value === ''
                    ? undefined
                    : event.target.value,
              })
            }
          >
            <option value="">全部模型</option>
            {modelOptions.map((model) => (
              <option key={model.id} value={model.id}>
                {model.display_name ?? model.model_name}
              </option>
            ))}
          </select>
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="usage-filter-status">状态</Label>
          <select
            id="usage-filter-status"
            className={selectClassName}
            value={filter.status ?? ''}
            onChange={(event) =>
              updateFilter({
                status:
                  event.target.value === ''
                    ? undefined
                    : (event.target.value as AiUsageStatus),
              })
            }
          >
            {statusOptions.map(([value, label]) => (
              <option key={value || 'all'} value={value}>
                {label}
              </option>
            ))}
          </select>
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="usage-filter-request-type">请求类型</Label>
          <Input
            id="usage-filter-request-type"
            placeholder="如 probe_connectivity"
            value={filter.request_type ?? ''}
            onChange={(event) =>
              updateFilter({
                request_type:
                  event.target.value === ''
                    ? undefined
                    : event.target.value,
              })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="usage-filter-page-size">每页条数</Label>
          <select
            id="usage-filter-page-size"
            className={selectClassName}
            value={pageSize}
            onChange={(event) =>
              setFilter((previous) => ({
                ...previous,
                page: 1,
                page_size: Number(event.target.value),
              }))
            }
          >
            <option value={10}>10</option>
            <option value={20}>20</option>
            <option value={50}>50</option>
          </select>
        </div>
      </section>

      <QueryState
        isLoading={usageQuery.isPending}
        isError={usageQuery.isError}
        error={usageQuery.error}
        isEmpty={
          !usageQuery.isPending && !usageQuery.isError && total === 0
        }
        emptyTitle="暂无用量记录"
        emptyDescription="探测模型或执行 AI 生成后，每次请求尝试会显示在这里。"
        onRetry={() => void usageQuery.refetch()}
      >
        <div className="flex flex-col gap-3">
          <div className="overflow-hidden rounded-xl border">
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>时间</TableHead>
                  <TableHead>服务商 / 模型</TableHead>
                  <TableHead>请求类型</TableHead>
                  <TableHead>状态</TableHead>
                  <TableHead>延迟</TableHead>
                  <TableHead>Tokens</TableHead>
                  <TableHead>HTTP</TableHead>
                  <TableHead>错误</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {items.map((usage) => (
                  <TableRow key={usage.id}>
                    <TableCell className="whitespace-nowrap">
                      {formatTime(usage.request_at || usage.created_at)}
                    </TableCell>
                    <TableCell>
                      <span className="font-medium">
                        {usage.provider_name}
                      </span>
                      <p className="text-xs text-muted-foreground">
                        {usage.model_name === ''
                          ? '—'
                          : usage.model_name}
                      </p>
                    </TableCell>
                    <TableCell className="font-mono text-xs">
                      {usage.request_type}
                    </TableCell>
                    <TableCell>
                      <Badge variant={statusVariant(usage.status)}>
                        {AI_USAGE_STATUS_LABELS[usage.status]}
                      </Badge>
                    </TableCell>
                    <TableCell>
                      {usage.latency_ms === null
                        ? '—'
                        : `${usage.latency_ms} ms`}
                    </TableCell>
                    <TableCell>{usage.total_tokens ?? '—'}</TableCell>
                    <TableCell>{usage.http_status ?? '—'}</TableCell>
                    <TableCell className="max-w-xs truncate text-xs">
                      {usage.error_message ?? usage.error_code ?? '—'}
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </div>

          <div className="flex flex-wrap items-center justify-between gap-3 text-sm text-muted-foreground">
            <span>共 {total} 条</span>
            <div className="flex items-center gap-2">
              <span>
                第 {page} / {pageCount} 页
              </span>
              <Button
                size="sm"
                variant="outline"
                disabled={page <= 1}
                onClick={() =>
                  setFilter((previous) => ({
                    ...previous,
                    page: Math.max(1, page - 1),
                  }))
                }
              >
                上一页
              </Button>
              <Button
                size="sm"
                variant="outline"
                disabled={page >= pageCount}
                onClick={() =>
                  setFilter((previous) => ({
                    ...previous,
                    page: page + 1,
                  }))
                }
              >
                下一页
              </Button>
            </div>
          </div>
        </div>
      </QueryState>
    </section>
  )
}
