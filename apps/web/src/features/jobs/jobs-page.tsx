import { useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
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
import { toast } from 'sonner'
import { contentErrorMessage } from '@/features/content/content-hooks'
import type {
  Job,
  JobFilter,
  JobKind,
  JobStatus,
} from '@/lib/contracts/jobs'
import { isJobActive, useCancelJob, useJobs } from './content-hooks'
import {
  useJobSubscriptions,
  type JobSubscriptionMode,
} from './use-job-subscription'
import {
  JOB_KIND_LABELS,
  JOB_STATUS_LABELS,
} from './labels'
import { JobDetailDialog } from './job-detail-dialog'

const DEFAULT_FILTER: JobFilter = {
  page: 1,
  page_size: 20,
}

const selectClassName =
  'h-8 w-full rounded-lg border border-input bg-transparent px-2.5 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30'

const kindOptions: Array<[JobKind | '', string]> = [
  ['', '全部类型'],
  ...(Object.entries(JOB_KIND_LABELS) as Array<[JobKind, string]>),
]

const statusOptions: Array<[JobStatus | '', string]> = [
  ['', '全部状态'],
  ...(Object.entries(JOB_STATUS_LABELS) as Array<[JobStatus, string]>),
]

const relationTypeOptions: Array<[string, string]> = [
  ['', '全部关联类型'],
  ['document', '资料'],
  ['generation', '生成记录'],
]

function relationTypeLabel(type: string | null): string {
  if (type === 'document') {
    return '资料'
  }
  if (type === 'generation') {
    return '生成记录'
  }
  if (type === 'provider') {
    return '服务商'
  }
  return type ?? '—'
}

function formatTime(value: number): string {
  if (!value) {
    return '—'
  }
  return new Date(value).toLocaleString('zh-CN', { hour12: false })
}

function statusVariant(status: JobStatus) {
  if (status === 'failed') {
    return 'destructive' as const
  }
  if (status === 'succeeded') {
    return 'default' as const
  }
  if (status === 'partial') {
    return 'secondary' as const
  }
  return 'outline' as const
}

function jobErrorText(job: Job): string {
  if (job.error_message) {
    return job.error_code
      ? `${job.error_code}：${job.error_message}`
      : job.error_message
  }
  return job.error_code ?? '—'
}

export function JobsPage() {
  const [filter, setFilter] = useState<JobFilter>(() => ({
    ...DEFAULT_FILTER,
  }))
  const queryClient = useQueryClient()
  const [selectedJobId, setSelectedJobId] = useState<string | null>(null)
  const [cancelError, setCancelError] = useState<string | null>(null)
  const [subscriptionMode, setSubscriptionMode] =
    useState<JobSubscriptionMode>('connecting')
  const jobsQuery = useJobs(filter, {
    poll: subscriptionMode !== 'subscribed',
  })
  const cancelMutation = useCancelJob()
  const jobs = jobsQuery.data?.items ?? []
  const total = jobsQuery.data?.total ?? 0
  const page = filter.page ?? 1
  const pageSize = filter.page_size ?? 20
  const pageCount = Math.max(1, Math.ceil(total / pageSize))
  const activeJobIds = jobs
    .filter((job) => isJobActive(job.status))
    .map((job) => job.id)
  useJobSubscriptions(activeJobIds, {
    enabled: activeJobIds.length > 0,
    onModeChange: setSubscriptionMode,
    onEvent: (event) => {
      if (event.type === 'event' && event.event.event_type === 'log') {
        return
      }
      void queryClient.invalidateQueries({ queryKey: ['jobs', 'list'] })
    },
  })

  function updateFilter(patch: Partial<JobFilter>) {
    setFilter((previous) => ({ ...previous, ...patch, page: 1 }))
  }

  async function cancelJob(id: string) {
    setCancelError(null)
    try {
      await cancelMutation.mutateAsync(id)
      toast.success('已请求取消任务')
    } catch (caught) {
      const message = contentErrorMessage(caught)
      setCancelError(message)
      toast.error(message)
    }
  }

  return (
    <div className="mx-auto flex max-w-[1500px] flex-col gap-5">
      <header className="space-y-1">
        <p className="text-[11px] font-medium tracking-[0.22em] text-muted-foreground uppercase">
          Phase 4 · Jobs
        </p>
        <h1 className="text-3xl font-semibold tracking-tight">任务</h1>
        <p className="max-w-3xl text-sm leading-6 text-muted-foreground">
          查看解析、OCR、知识点提取与题目生成等持久化任务的进度、尝试、错误与日志。运行中任务会自动刷新，取消会先请求停止。
        </p>
      </header>

      <section
        aria-label="任务筛选"
        className="grid gap-3 rounded-xl border bg-card p-4 md:grid-cols-2 xl:grid-cols-6"
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="job-filter-kind">任务类型</Label>
          <select
            id="job-filter-kind"
            className={selectClassName}
            value={filter.kind ?? ''}
            onChange={(event) =>
              updateFilter({
                kind:
                  event.target.value === ''
                    ? undefined
                    : (event.target.value as JobKind),
              })
            }
          >
            {kindOptions.map(([value, label]) => (
              <option key={value || 'all'} value={value}>
                {label}
              </option>
            ))}
          </select>
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="job-filter-status">状态</Label>
          <select
            id="job-filter-status"
            className={selectClassName}
            value={filter.status ?? ''}
            onChange={(event) =>
              updateFilter({
                status:
                  event.target.value === ''
                    ? undefined
                    : (event.target.value as JobStatus),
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
          <Label htmlFor="job-filter-relation">关联类型</Label>
          <select
            id="job-filter-relation"
            className={selectClassName}
            value={filter.related_entity_type ?? ''}
            onChange={(event) =>
              updateFilter({
                related_entity_type:
                  event.target.value === ''
                    ? undefined
                    : event.target.value,
              })
            }
          >
            {relationTypeOptions.map(([value, label]) => (
              <option key={value || 'all'} value={value}>
                {label}
              </option>
            ))}
          </select>
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="job-filter-entity-id">关联实体 ID</Label>
          <Input
            id="job-filter-entity-id"
            placeholder="如 generation-1"
            value={filter.related_entity_id ?? ''}
            onChange={(event) =>
              updateFilter({
                related_entity_id:
                  event.target.value === ''
                    ? undefined
                    : event.target.value,
              })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="job-filter-page-size">每页条数</Label>
          <select
            id="job-filter-page-size"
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
        <div className="flex items-end">
          <span className="text-sm text-muted-foreground">
            共 {total} 个任务
          </span>
        </div>
      </section>

      {cancelError ? (
        <p role="alert" className="text-sm text-destructive">
          {cancelError}
        </p>
      ) : null}

      <QueryState
        isLoading={jobsQuery.isPending}
        isError={jobsQuery.isError}
        error={jobsQuery.error}
        isEmpty={!jobsQuery.isPending && !jobsQuery.isError && total === 0}
        emptyTitle="暂无任务"
        emptyDescription="资料解析、OCR 与 AI 生成任务会在这里显示进度和日志。"
        onRetry={() => void jobsQuery.refetch()}
      >
        <div className="flex flex-col gap-3">
          <div className="overflow-hidden rounded-xl border">
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>任务</TableHead>
                  <TableHead>类型</TableHead>
                  <TableHead>状态</TableHead>
                  <TableHead>进度</TableHead>
                  <TableHead>尝试</TableHead>
                  <TableHead>关联实体</TableHead>
                  <TableHead>错误</TableHead>
                  <TableHead>更新时间</TableHead>
                  <TableHead className="text-right">操作</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {jobs.map((job) => {
                  const active = isJobActive(job.status)
                  const canceling =
                    cancelMutation.isPending &&
                    cancelMutation.variables === job.id
                  return (
                    <TableRow key={job.id}>
                      <TableCell>
                        <span
                          className="font-mono text-xs"
                          title={job.id}
                        >
                          {job.id}
                        </span>
                      </TableCell>
                      <TableCell>
                        <Badge variant="outline">
                          {JOB_KIND_LABELS[job.kind]}
                        </Badge>
                      </TableCell>
                      <TableCell>
                        <Badge variant={statusVariant(job.status)}>
                          {JOB_STATUS_LABELS[job.status]}
                        </Badge>
                        {job.cancel_requested && active ? (
                          <p className="mt-1 text-xs text-muted-foreground">
                            取消中
                          </p>
                        ) : null}
                      </TableCell>
                      <TableCell>
                        <span className="text-xs">{job.progress}%</span>
                        <div
                          role="progressbar"
                          aria-label={`任务 ${job.id} 进度`}
                          aria-valuemin={0}
                          aria-valuemax={100}
                          aria-valuenow={job.progress}
                          className="mt-1 h-1.5 w-20 overflow-hidden rounded bg-muted"
                        >
                          <div
                            className="h-full bg-primary"
                            style={{
                              width: `${Math.min(100, Math.max(0, job.progress))}%`,
                            }}
                          />
                        </div>
                      </TableCell>
                      <TableCell className="text-xs text-muted-foreground">
                        {job.attempt}/{job.max_attempts}
                      </TableCell>
                      <TableCell className="max-w-xs text-xs text-muted-foreground">
                        {job.related_entity_type ? (
                          <>
                            <p>
                              {relationTypeLabel(job.related_entity_type)}
                            </p>
                            <p className="truncate font-mono">
                              {job.related_entity_id ?? '—'}
                            </p>
                          </>
                        ) : (
                          '—'
                        )}
                      </TableCell>
                      <TableCell className="max-w-xs truncate text-xs">
                        {jobErrorText(job)}
                      </TableCell>
                      <TableCell className="whitespace-nowrap text-xs text-muted-foreground">
                        {formatTime(job.updated_at)}
                      </TableCell>
                      <TableCell>
                        <div className="flex justify-end gap-1">
                          <Button
                            size="sm"
                            variant="outline"
                            aria-label={`查看任务 ${job.id}`}
                            onClick={() => setSelectedJobId(job.id)}
                          >
                            详情
                          </Button>
                          {active ? (
                            job.cancel_requested || canceling ? (
                              <Button
                                size="sm"
                                variant="outline"
                                disabled
                              >
                                取消中…
                              </Button>
                            ) : (
                              <Button
                                size="sm"
                                variant="destructive"
                                aria-label={`取消任务 ${job.id}`}
                                onClick={() => void cancelJob(job.id)}
                              >
                                取消
                              </Button>
                            )
                          ) : null}
                        </div>
                      </TableCell>
                    </TableRow>
                  )
                })}
              </TableBody>
            </Table>
          </div>

          <div className="flex flex-wrap items-center justify-between gap-3 text-sm text-muted-foreground">
            <span>第 {page} / {pageCount} 页</span>
            <div className="flex items-center gap-2">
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

      {selectedJobId !== null ? (
        <JobDetailDialog
          key={selectedJobId}
          open
          jobId={selectedJobId}
          onOpenChange={(open) => {
            if (!open) {
              setSelectedJobId(null)
            }
          }}
        />
      ) : null}
    </div>
  )
}
