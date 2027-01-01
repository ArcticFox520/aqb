import { useState } from 'react'
import { useQueryClient, type QueryClient } from '@tanstack/react-query'
import { Link, useParams } from 'react-router-dom'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { QueryState } from '@/components/query-state'
import { useJobLogs, isJobActive } from '@/features/jobs/content-hooks'
import {
  useJobSubscription,
  type JobSubscriptionMode,
} from '@/features/jobs/use-job-subscription'
import {
  JOB_KIND_LABELS,
  JOB_LOG_LEVEL_LABELS,
  JOB_STATUS_LABELS,
} from '@/features/jobs/labels'
import type { GenerationDetailResponse } from '@/lib/contracts/ai'
import type {
  Job,
  JobStatus,
  JobStreamEvent,
} from '@/lib/contracts/jobs'
import { queryKeys } from '@/lib/query-keys'
import { useGeneration } from './content-hooks'
import { GenerationReview } from './generation-review'
import {
  GENERATION_STATUS_LABELS,
  GENERATION_TASK_TYPE_LABELS,
} from './labels'

function asRecord(value: unknown): Record<string, unknown> | null {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null
}

function patchGenerationJob(
  queryClient: QueryClient,
  generationId: string,
  event: JobStreamEvent,
): void {
  if (event.type === 'snapshot') {
    queryClient.setQueryData<GenerationDetailResponse>(
      queryKeys.ai.generations.detail(generationId),
      (current) =>
        current === undefined
          ? current
          : { ...current, job: event.snapshot.job },
    )
    if (!isJobActive(event.snapshot.job.status)) {
      void queryClient.invalidateQueries({
        queryKey: queryKeys.ai.generations.detail(generationId),
      })
    }
    return
  }
  if (event.type !== 'event') {
    return
  }
  const eventType = event.event.event_type
  if (eventType === 'log') {
    return
  }
  if (eventType === 'progress') {
    const payload = asRecord(event.event.payload)
    queryClient.setQueryData<GenerationDetailResponse>(
      queryKeys.ai.generations.detail(generationId),
      (current) => {
        if (!current?.job) {
          return current
        }
        const job: Job = {
          ...current.job,
          updated_at: event.event.created_at,
        }
        const progress = payload?.progress
        if (typeof progress === 'number' && Number.isFinite(progress)) {
          job.progress = Math.min(100, Math.max(0, progress))
        }
        const status = payload?.status
        if (typeof status === 'string') {
          job.status = status as JobStatus
        }
        const cancelRequested = payload?.cancel_requested
        if (typeof cancelRequested === 'boolean') {
          job.cancel_requested = cancelRequested
        }
        return { ...current, job }
      },
    )
    return
  }
  void queryClient.invalidateQueries({
    queryKey: queryKeys.ai.generations.detail(generationId),
  })
}

function asArray(value: unknown): unknown[] {
  return Array.isArray(value) ? value : []
}

function numberValue(record: Record<string, unknown>, key: string): number {
  const value = record[key]
  return typeof value === 'number' && Number.isFinite(value) ? value : 0
}

function stringValue(record: Record<string, unknown>, key: string): string {
  const value = record[key]
  return typeof value === 'string' ? value : ''
}

function formatTime(value: number | null | undefined): string {
  if (!value) {
    return '—'
  }
  return new Date(value).toLocaleString('zh-CN', { hour12: false })
}

function generationStatusVariant(
  status: GenerationDetailResponse['status'],
) {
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

function ExtractionResultView({
  result,
}: {
  result: Record<string, unknown>
}) {
  const points = asArray(result.points)
    .map((entry) => asRecord(entry))
    .filter((entry): entry is Record<string, unknown> => entry !== null)
  const errors = asArray(result.errors)
    .map((entry) => asRecord(entry))
    .filter((entry): entry is Record<string, unknown> => entry !== null)

  return (
    <div className="flex flex-col gap-3 text-sm">
      <div className="flex flex-wrap gap-2">
        <Badge variant="outline">
          分块 {numberValue(result, 'chunks_succeeded')} /{' '}
          {numberValue(result, 'chunks_total')} 成功
        </Badge>
        {numberValue(result, 'chunks_failed') > 0 ? (
          <Badge variant="destructive">
            失败 {numberValue(result, 'chunks_failed')}
          </Badge>
        ) : null}
        <Badge variant="secondary">
          新增知识点 {numberValue(result, 'created')}
        </Badge>
        <Badge variant="outline">
          已存在 {numberValue(result, 'existing')}
        </Badge>
      </div>
      {points.length > 0 ? (
        <div>
          <p className="font-medium">提取结果</p>
          <ul className="mt-1 list-inside list-disc text-muted-foreground">
            {points.map((point, index) => (
              <li key={`${stringValue(point, 'id')}-${index}`}>
                {stringValue(point, 'name') || stringValue(point, 'id')}
                {point.created === true ? '（新增）' : '（已存在）'}
              </li>
            ))}
          </ul>
        </div>
      ) : (
        <p className="text-muted-foreground">没有提取到知识点。</p>
      )}
      {errors.length > 0 ? (
        <div>
          <p className="font-medium text-destructive">错误</p>
          <ul className="mt-1 list-inside list-disc text-xs text-muted-foreground">
            {errors.map((entry, index) => (
              <li key={index}>{stringValue(entry, 'message') || '—'}</li>
            ))}
          </ul>
        </div>
      ) : null}
    </div>
  )
}

function QuestionResultView({
  detail,
}: {
  detail: GenerationDetailResponse
}) {
  const result = asRecord(detail.result) ?? {}
  const skipped = asArray(result.skipped)
    .map((entry) => asRecord(entry))
    .filter((entry): entry is Record<string, unknown> => entry !== null)
  const counts = asRecord(result.counts)

  return (
    <div className="flex flex-col gap-3 text-sm">
      <div className="flex flex-wrap gap-2">
        <Badge variant="outline">
          请求 {numberValue(result, 'requested')}
        </Badge>
        <Badge variant="outline">
          生成 {numberValue(result, 'generated')}
        </Badge>
        <Badge variant="outline">跳过 {skipped.length}</Badge>
        {result.auto_extracted === true ? (
          <Badge variant="secondary">已自动提取知识点</Badge>
        ) : null}
        {result.truncated_source === true ? (
          <Badge variant="destructive">来源已截断</Badge>
        ) : null}
      </div>
      {counts ? (
        <p className="text-muted-foreground">
          结果计数：总计 {numberValue(counts, 'total')} · 待审核{' '}
          {numberValue(counts, 'pending_review')} · 已通过{' '}
          {numberValue(counts, 'approved')} · 已驳回{' '}
          {numberValue(counts, 'rejected')}
        </p>
      ) : null}
      {skipped.length > 0 ? (
        <div>
          <p className="font-medium">跳过项</p>
          <ul className="mt-1 space-y-1 text-xs text-muted-foreground">
            {skipped.map((entry, index) => (
              <li key={index}>
                第 {numberValue(entry, 'index') + 1} 项：
                {stringValue(entry, 'reason') || '—'}
              </li>
            ))}
          </ul>
        </div>
      ) : null}
      <p className="text-xs text-muted-foreground">
        待审核 {detail.counts.pending_review} · 已通过{' '}
        {detail.counts.approved} · 已驳回 {detail.counts.rejected}
      </p>
    </div>
  )
}

export function GenerationDetailPage() {
  const params = useParams<{ id: string }>()
  const id = params.id
  const queryClient = useQueryClient()
  const [subscriptionMode, setSubscriptionMode] =
    useState<JobSubscriptionMode>('connecting')
  const generationQuery = useGeneration(id, {
    poll: subscriptionMode !== 'subscribed',
  })
  const detail = generationQuery.data
  const job = detail?.job ?? null
  const jobId = job?.id ?? detail?.job_id ?? undefined
  const [logPage, setLogPage] = useState(1)
  const logPageSize = 20
  const active = job
    ? isJobActive(job.status)
    : detail?.status === 'pending' || detail?.status === 'running'
  const liveMode = useJobSubscription(jobId, {
    enabled: Boolean(jobId) && active,
    onModeChange: setSubscriptionMode,
    onEvent: (event) => {
      if (id !== undefined) {
        patchGenerationJob(queryClient, id, event)
      }
    },
  })
  const logsQuery = useJobLogs(
    jobId,
    logPage,
    logPageSize,
    active && liveMode !== 'subscribed',
  )
  const logs = logsQuery.data?.items ?? []
  const logTotal = logsQuery.data?.total ?? 0
  const logPageCount = Math.max(1, Math.ceil(logTotal / logPageSize))

  return (
    <div className="mx-auto flex max-w-6xl flex-col gap-5">
      <header className="flex flex-col gap-3 sm:flex-row sm:items-end sm:justify-between">
        <div className="space-y-1">
          <p className="text-[11px] font-medium tracking-[0.22em] text-muted-foreground uppercase">
            Phase 4 · AI Generation
          </p>
          <h1 className="text-3xl font-semibold tracking-tight">生成详情</h1>
        </div>
        <div className="flex flex-wrap gap-2">
          <Link
            to="/generations"
            className="inline-flex h-8 items-center rounded-lg border px-2.5 text-sm font-medium underline-offset-4 hover:underline"
          >
            返回生成记录
          </Link>
          <Link
            to="/generate"
            className="inline-flex h-8 items-center rounded-lg border px-2.5 text-sm font-medium underline-offset-4 hover:underline"
          >
            新建生成
          </Link>
        </div>
      </header>

      <QueryState
        isLoading={generationQuery.isPending}
        isError={generationQuery.isError}
        error={generationQuery.error}
        onRetry={() => void generationQuery.refetch()}
      >
        {detail ? (
          <div className="flex flex-col gap-5">
            <Card>
              <CardHeader>
                <div className="flex flex-wrap items-center gap-2">
                  <Badge>{GENERATION_TASK_TYPE_LABELS[detail.task_type]}</Badge>
                  <Badge variant={generationStatusVariant(detail.status)}>
                    {GENERATION_STATUS_LABELS[detail.status]}
                  </Badge>
                  {detail.provider_name || detail.model_name ? (
                    <Badge variant="outline">
                      {detail.provider_name ?? '—'} /{' '}
                      {detail.model_name ?? '—'}
                    </Badge>
                  ) : null}
                </div>
                <CardTitle className="text-xl">生成 {detail.id}</CardTitle>
                <CardDescription>
                  创建 {formatTime(detail.created_at)} · 开始{' '}
                  {formatTime(detail.started_at)} · 结束{' '}
                  {formatTime(detail.finished_at)}
                </CardDescription>
              </CardHeader>
              <CardContent className="space-y-3 text-sm">
                {detail.error_message ? (
                  <p
                    role="alert"
                    className="rounded-lg border border-destructive/30 bg-destructive/5 p-3 text-destructive"
                  >
                    {detail.error_code ? `${detail.error_code}：` : ''}
                    {detail.error_message}
                  </p>
                ) : null}
                <div className="flex flex-wrap gap-3 text-muted-foreground">
                  <span>题库：{detail.bank_id ?? '—'}</span>
                  <span>资料：{detail.document_id ?? '—'}</span>
                  <span>结果数量：{detail.result_count}</span>
                </div>
              </CardContent>
            </Card>

            <Card>
              <CardHeader>
                <CardTitle>结果</CardTitle>
                <CardDescription>结构化结果与跳过 / 提取明细</CardDescription>
              </CardHeader>
              <CardContent className="space-y-3">
                {detail.task_type === 'knowledge_extraction' ? (
                  <ExtractionResultView
                    result={asRecord(detail.result) ?? {}}
                  />
                ) : (
                  <QuestionResultView detail={detail} />
                )}
                {detail.result !== null ? (
                  <details className="text-xs">
                    <summary className="cursor-pointer text-muted-foreground">
                      原始结果 JSON
                    </summary>
                    <pre className="mt-2 max-h-80 overflow-auto rounded-lg border bg-muted/30 p-2">
                      {JSON.stringify(detail.result, null, 2)}
                    </pre>
                  </details>
                ) : null}
              </CardContent>
            </Card>

            <Card>
              <CardHeader>
                <CardTitle>参数</CardTitle>
                <CardDescription>创建时固定的规范化参数</CardDescription>
              </CardHeader>
              <CardContent>
                <pre className="max-h-80 overflow-auto rounded-lg border bg-muted/30 p-2 text-xs">
                  {JSON.stringify(detail.params ?? null, null, 2)}
                </pre>
              </CardContent>
            </Card>

            <Card>
              <CardHeader>
                <CardTitle className="flex flex-wrap items-center gap-2">
                  最新任务
                  {job ? (
                    <Badge
                      variant={
                        job.status === 'failed'
                          ? 'destructive'
                          : job.status === 'succeeded'
                            ? 'default'
                            : 'outline'
                      }
                    >
                      {JOB_STATUS_LABELS[job.status]}
                    </Badge>
                  ) : null}
                </CardTitle>
                <CardDescription>
                  {job
                    ? `${JOB_KIND_LABELS[job.kind]} · 任务 ${job.id}`
                    : detail.job_id
                      ? `任务 ${detail.job_id}`
                      : '尚未关联任务'}
                </CardDescription>
              </CardHeader>
              <CardContent className="flex flex-col gap-3 text-sm">
                {job ? (
                  <>
                    <p className="text-muted-foreground">
                      进度 {job.progress}% · 第 {job.attempt}/
                      {job.max_attempts} 次尝试
                    </p>
                    <div
                      role="progressbar"
                      aria-label="生成任务进度"
                      aria-valuemin={0}
                      aria-valuemax={100}
                      aria-valuenow={job.progress}
                      className="h-2 w-full overflow-hidden rounded bg-muted"
                    >
                      <div
                        className="h-full bg-primary transition-[width]"
                        style={{
                          width: `${Math.min(100, Math.max(0, job.progress))}%`,
                        }}
                      />
                    </div>
                    {job.error_message ? (
                      <p className="text-destructive">{job.error_message}</p>
                    ) : null}
                  </>
                ) : (
                  <p className="text-muted-foreground">暂无任务摘要。</p>
                )}
                <div>
                  <p className="font-medium">任务日志</p>
                  {logsQuery.isPending ? (
                    <p className="text-muted-foreground">日志加载中…</p>
                  ) : logsQuery.isError ? (
                    <p className="text-destructive">无法获取任务日志</p>
                  ) : logs.length === 0 ? (
                    <p className="text-muted-foreground">暂无任务日志</p>
                  ) : (
                    <ul className="mt-1 space-y-1">
                      {logs.map((log) => (
                        <li
                          key={log.id}
                          className="flex flex-wrap gap-2 rounded border bg-muted/20 px-2 py-1 text-xs"
                        >
                          <span className="text-muted-foreground">
                            {formatTime(log.created_at)}
                          </span>
                          <Badge variant="outline">
                            {JOB_LOG_LEVEL_LABELS[log.level]}
                          </Badge>
                          <span>{log.message}</span>
                        </li>
                      ))}
                    </ul>
                  )}
                  {logTotal > logPageSize ? (
                    <div className="mt-2 flex items-center gap-2 text-xs text-muted-foreground">
                      <span>
                        第 {logPage} / {logPageCount} 页
                      </span>
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={logPage <= 1}
                        onClick={() =>
                          setLogPage((current) => Math.max(1, current - 1))
                        }
                      >
                        上一页
                      </Button>
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={logPage >= logPageCount}
                        onClick={() => setLogPage((current) => current + 1)}
                      >
                        下一页
                      </Button>
                    </div>
                  ) : null}
                </div>
              </CardContent>
            </Card>

            {detail.task_type === 'question_generation' ? (
              <GenerationReview
                generationId={detail.id}
                items={detail.items}
                counts={detail.counts}
                onRefresh={() => {
                  void generationQuery.refetch()
                  void logsQuery.refetch()
                }}
                refreshing={generationQuery.isFetching}
              />
            ) : null}
          </div>
        ) : null}
      </QueryState>
    </div>
  )
}
