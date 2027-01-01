import { useState } from 'react'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { QueryState } from '@/components/query-state'
import { useJob, useJobLogs, isJobActive } from './content-hooks'
import {
  useJobSubscription,
  type JobSubscriptionMode,
} from './use-job-subscription'
import {
  JOB_KIND_LABELS,
  JOB_LOG_LEVEL_LABELS,
  JOB_STATUS_LABELS,
} from './labels'

const LOG_PAGE_SIZE = 20

const RESULT_FIELD_LABELS: Array<[string, string]> = [
  ['pages_total', '总页数'],
  ['pages_succeeded', '成功页数'],
  ['pages_failed', '失败页数'],
  ['ocr_pages', 'OCR 页数'],
  ['chunks_total', '分块总数'],
  ['chunks_succeeded', '成功分块'],
  ['chunks_failed', '失败分块'],
  ['requested', '请求数量'],
  ['generated', '生成数量'],
  ['created', '新增数量'],
  ['existing', '已存在数量'],
  ['auto_extracted', '自动提取知识点'],
  ['truncated_source', '来源已截断'],
]

function asRecord(value: unknown): Record<string, unknown> | null {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null
}

function formatResultValue(key: string, value: unknown): string {
  if (typeof value === 'boolean') {
    return value ? '是' : '否'
  }
  if (typeof value === 'number' || typeof value === 'string') {
    return String(value)
  }
  void key
  return '—'
}

function safeResultSummary(
  result: unknown,
): Array<{ label: string; value: string }> {
  const record = asRecord(result)
  if (!record) {
    return []
  }
  const summary: Array<{ label: string; value: string }> = []
  for (const [key, label] of RESULT_FIELD_LABELS) {
    if (!(key in record)) {
      continue
    }
    const value = record[key]
    if (
      typeof value === 'number' ||
      typeof value === 'string' ||
      typeof value === 'boolean'
    ) {
      summary.push({
        label,
        value: formatResultValue(key, value),
      })
    }
  }
  const counts = asRecord(record.counts)
  if (counts) {
    const countFields: Array<[string, string]> = [
      ['total', '结果总数'],
      ['pending_review', '待审核'],
      ['approved', '已通过'],
      ['rejected', '已驳回'],
    ]
    for (const [key, label] of countFields) {
      const value = counts[key]
      if (typeof value === 'number') {
        summary.push({ label, value: String(value) })
      }
    }
  }
  if (Array.isArray(record.skipped)) {
    summary.push({ label: '跳过数量', value: String(record.skipped.length) })
  }
  if (Array.isArray(record.errors)) {
    summary.push({ label: '错误数量', value: String(record.errors.length) })
  }
  if (Array.isArray(record.points)) {
    summary.push({ label: '知识点数量', value: String(record.points.length) })
  }
  return summary
}

function relatedEntityTypeLabel(type: string | null): string {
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

function formatTime(value: number | null | undefined): string {
  if (!value) {
    return '—'
  }
  return new Date(value).toLocaleString('zh-CN', { hour12: false })
}

function statusVariant(status: string) {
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

interface JobDetailDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  jobId: string
}

export function JobDetailDialog({
  open,
  onOpenChange,
  jobId,
}: JobDetailDialogProps) {
  const [logPage, setLogPage] = useState(1)
  const [subscriptionMode, setSubscriptionMode] =
    useState<JobSubscriptionMode>('connecting')
  const jobQuery = useJob(jobId, {
    poll: subscriptionMode !== 'subscribed',
  })
  const job = jobQuery.data
  const active = job !== undefined && isJobActive(job.status)
  const liveMode = useJobSubscription(jobId, {
    enabled: active,
    onModeChange: setSubscriptionMode,
  })
  const logsQuery = useJobLogs(jobId, logPage, LOG_PAGE_SIZE, active, {
    poll: liveMode !== 'subscribed',
  })
  const logs = logsQuery.data?.items ?? []
  const logTotal = logsQuery.data?.total ?? 0
  const logPageCount = Math.max(1, Math.ceil(logTotal / LOG_PAGE_SIZE))
  const resultSummary = safeResultSummary(job?.result)

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-3xl">
        <DialogHeader>
          <DialogTitle>任务详情</DialogTitle>
          <DialogDescription>
            任务 {jobId}；只展示安全结果摘要与日志消息，不展示任务 payload、存储路径或密钥。
          </DialogDescription>
        </DialogHeader>

        <QueryState
          isLoading={jobQuery.isPending}
          isError={jobQuery.isError}
          error={jobQuery.error}
          onRetry={() => void jobQuery.refetch()}
        >
          {job ? (
            <div className="flex max-h-[70vh] flex-col gap-4 overflow-y-auto pr-1 text-sm">
              <div className="flex flex-wrap items-center gap-2">
                <Badge variant="outline">{JOB_KIND_LABELS[job.kind]}</Badge>
                <Badge variant={statusVariant(job.status)}>
                  {JOB_STATUS_LABELS[job.status]}
                </Badge>
                {job.cancel_requested ? (
                  <Badge variant="outline">取消中</Badge>
                ) : null}
                <span className="text-xs text-muted-foreground">
                  第 {job.attempt}/{job.max_attempts} 次尝试
                </span>
              </div>

              <div className="flex flex-col gap-1">
                <div className="flex items-center justify-between text-xs text-muted-foreground">
                  <span>进度</span>
                  <span>{job.progress}%</span>
                </div>
                <div
                  role="progressbar"
                  aria-label={`任务 ${job.id} 进度`}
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
              </div>

              <dl className="grid gap-3 sm:grid-cols-2">
                <div>
                  <dt className="text-muted-foreground">关联实体</dt>
                  <dd>
                    {job.related_entity_type
                      ? `${relatedEntityTypeLabel(job.related_entity_type)} / ${job.related_entity_id ?? '—'}`
                      : '—'}
                  </dd>
                </div>
                <div>
                  <dt className="text-muted-foreground">优先级</dt>
                  <dd>{job.priority}</dd>
                </div>
                <div>
                  <dt className="text-muted-foreground">创建时间</dt>
                  <dd>{formatTime(job.created_at)}</dd>
                </div>
                <div>
                  <dt className="text-muted-foreground">更新时间</dt>
                  <dd>{formatTime(job.updated_at)}</dd>
                </div>
                <div>
                  <dt className="text-muted-foreground">开始时间</dt>
                  <dd>{formatTime(job.started_at)}</dd>
                </div>
                <div>
                  <dt className="text-muted-foreground">结束时间</dt>
                  <dd>{formatTime(job.finished_at)}</dd>
                </div>
              </dl>

              {job.error_code || job.error_message ? (
                <p
                  role="alert"
                  className="rounded-lg border border-destructive/30 bg-destructive/5 p-2 text-destructive"
                >
                  {job.error_code ? `${job.error_code}：` : ''}
                  {job.error_message ?? ''}
                </p>
              ) : null}

              <section
                aria-label="结果摘要"
                className="flex flex-col gap-2 rounded-lg border p-3"
              >
                <h3 className="font-medium">结果摘要</h3>
                {resultSummary.length === 0 ? (
                  <p className="text-muted-foreground">暂无结果摘要</p>
                ) : (
                  <dl className="grid gap-2 sm:grid-cols-3">
                    {resultSummary.map((entry) => (
                      <div key={entry.label}>
                        <dt className="text-xs text-muted-foreground">
                          {entry.label}
                        </dt>
                        <dd>{entry.value}</dd>
                      </div>
                    ))}
                  </dl>
                )}
              </section>

              <section
                aria-label="任务日志"
                className="flex flex-col gap-2 rounded-lg border p-3"
              >
                <div className="flex items-center justify-between gap-2">
                  <h3 className="font-medium">任务日志</h3>
                  <span className="text-xs text-muted-foreground">
                    共 {logTotal} 条
                  </span>
                </div>
                {logsQuery.isPending ? (
                  <p className="text-muted-foreground">日志加载中…</p>
                ) : logsQuery.isError ? (
                  <p className="text-destructive">无法获取任务日志</p>
                ) : logs.length === 0 ? (
                  <p className="text-muted-foreground">暂无任务日志</p>
                ) : (
                  <ul className="space-y-1">
                    {logs.map((log) => (
                      <li
                        key={log.id}
                        className="flex flex-wrap items-center gap-2 rounded border bg-muted/20 px-2 py-1 text-xs"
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
                {logTotal > LOG_PAGE_SIZE ? (
                  <div className="flex items-center gap-2 text-xs text-muted-foreground">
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
                      onClick={() =>
                        setLogPage((current) => current + 1)
                      }
                    >
                      下一页
                    </Button>
                  </div>
                ) : null}
              </section>
            </div>
          ) : null}
        </QueryState>

        <DialogFooter>
          <Button
            type="button"
            variant="outline"
            onClick={() => onOpenChange(false)}
          >
            关闭
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
