import { useEffect, useMemo, useRef, useState } from 'react'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Download, Trash2, Upload } from 'lucide-react'
import { toast } from 'sonner'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { contentErrorMessage } from '@/features/content/content-hooks'
import {
  isJobActive,
  useCancelJob,
  useJobInvalidation,
  useJobs,
} from '@/features/jobs/content-hooks'
import {
  JOB_KIND_LABELS,
  JOB_STATUS_LABELS,
} from '@/features/jobs/labels'
import { useAqbClient } from '@/lib/client-context'
import type {
  ExportFormat,
  QuestionBank,
  QuestionFilter,
} from '@/lib/contracts/content'
import type { Job, JobStatus } from '@/lib/contracts/jobs'
import type { ExportFileView } from '@/lib/contracts/transfers'
import { saveExportFile } from '@/lib/download'
import { QuestionImportDialog } from './question-import-dialog'

const selectClassName =
  'h-8 rounded-lg border border-input bg-transparent px-2.5 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30'

function formatTime(value: number): string {
  if (!value) {
    return '—'
  }
  return new Date(value).toLocaleString('zh-CN', { hour12: false })
}

function formatBytes(value: number): string {
  if (value < 1024) {
    return `${value} B`
  }
  if (value < 1024 * 1024) {
    return `${(value / 1024).toFixed(1)} KiB`
  }
  return `${(value / (1024 * 1024)).toFixed(1)} MiB`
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

interface QuestionTransferPanelProps {
  banks: QuestionBank[]
  filter: QuestionFilter
}

export function QuestionTransferPanel({
  banks,
  filter,
}: QuestionTransferPanelProps) {
  const client = useAqbClient()
  const queryClient = useQueryClient()
  const cancelMutation = useCancelJob()
  const invalidateJobs = useJobInvalidation()
  const [exportFormat, setExportFormat] = useState<ExportFormat>('json')
  const [importOpen, setImportOpen] = useState(false)
  const [actionError, setActionError] = useState<string | null>(null)
  const [actionMessage, setActionMessage] = useState<string | null>(null)

  const importJobsQuery = useJobs({
    kind: 'question_import',
    page: 1,
    page_size: 10,
  })
  const exportJobsQuery = useJobs({
    kind: 'question_export',
    page: 1,
    page_size: 10,
  })
  const transferJobs = useMemo<Job[]>(
    () =>
      [
        ...(importJobsQuery.data?.items ?? []),
        ...(exportJobsQuery.data?.items ?? []),
      ].sort((left, right) => right.created_at - left.created_at),
    [exportJobsQuery.data?.items, importJobsQuery.data?.items],
  )
  const activeTransfer = transferJobs.some((job) => isJobActive(job.status))
  const terminalSignature = transferJobs
    .filter((job) => !isJobActive(job.status))
    .map((job) => `${job.id}:${job.status}`)
    .join('|')
  const previousTerminalRef = useRef('')
  useEffect(() => {
    if (terminalSignature === previousTerminalRef.current) {
      return
    }
    previousTerminalRef.current = terminalSignature
    if (terminalSignature !== '') {
      void queryClient.invalidateQueries({ queryKey: ['exports'] })
    }
  }, [queryClient, terminalSignature])

  const exportsQuery = useQuery({
    queryKey: ['exports'],
    queryFn: () => client.exports.list({ page: 1, page_size: 50 }),
    refetchInterval: activeTransfer ? 2_000 : false,
  })

  const exportMutation = useMutation({
    mutationFn: (request: {
      format: ExportFormat
      filter: QuestionFilter
    }) => client.questions.exportAsync(request),
    onSuccess: () => {
      setActionError(null)
      void invalidateJobs.jobs()
      toast.success('已创建后台导出任务')
    },
    onError: (error) => {
      const message = contentErrorMessage(error)
      setActionError(message)
      toast.error(message)
    },
  })

  const downloadMutation = useMutation({
    mutationFn: async (item: ExportFileView) => {
      const file = await client.exports.download(item.id)
      return saveExportFile(file)
    },
    onSuccess: (saved) => {
      setActionError(null)
      setActionMessage(`已下载：${saved.filename}`)
      toast.success(`导出已保存：${saved.filename}`)
    },
    onError: (error) => {
      const message = contentErrorMessage(error)
      setActionError(message)
      toast.error(message)
    },
  })

  const deleteMutation = useMutation({
    mutationFn: (id: string) => client.exports.delete(id),
    onSuccess: () => {
      setActionError(null)
      void queryClient.invalidateQueries({ queryKey: ['exports'] })
      toast.success('导出文件已删除')
    },
    onError: (error) => {
      const message = contentErrorMessage(error)
      setActionError(message)
      toast.error(message)
    },
  })

  function cancelJob(id: string) {
    void cancelMutation
      .mutateAsync(id)
      .then(() => toast.success('已请求取消任务'))
      .catch((error) => {
        const message = contentErrorMessage(error)
        setActionError(message)
        toast.error(message)
      })
  }

  const exports = exportsQuery.data?.items ?? []

  return (
    <section
      aria-label="后台传输"
      className="flex flex-col gap-4 rounded-xl border bg-card p-4"
    >
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div className="space-y-1">
          <h2 className="font-heading text-base font-medium">后台传输</h2>
          <p className="text-sm text-muted-foreground">
            异步导入导出任务在后台执行；可查看进度、取消任务、下载或删除已生成的导出文件。
          </p>
        </div>
        <div className="flex flex-wrap items-end gap-2">
          <Button
            variant="outline"
            size="sm"
            onClick={() => setImportOpen(true)}
          >
            <Upload data-icon="inline-start" />
            后台导入
          </Button>
          <div className="flex items-center gap-1.5">
            <label
              htmlFor="question-transfer-export-format"
              className="text-sm"
            >
              后台导出格式
            </label>
            <select
              id="question-transfer-export-format"
              aria-label="后台导出格式"
              className={selectClassName}
              value={exportFormat}
              onChange={(event) =>
                setExportFormat(event.target.value as ExportFormat)
              }
            >
              <option value="json">JSON</option>
              <option value="xlsx">XLSX</option>
            </select>
          </div>
          <Button
            variant="outline"
            size="sm"
            disabled={exportMutation.isPending}
            onClick={() =>
              exportMutation.mutate({ format: exportFormat, filter })
            }
          >
            <Upload data-icon="inline-start" />
            {exportMutation.isPending ? '创建中…' : '后台导出'}
          </Button>
        </div>
      </div>

      {actionMessage ? (
        <p role="status" className="text-sm text-muted-foreground">
          {actionMessage}
        </p>
      ) : null}
      {actionError ? (
        <p role="alert" className="text-sm text-destructive">
          {actionError}
        </p>
      ) : null}

      <div className="grid gap-4 lg:grid-cols-2">
        <div className="flex flex-col gap-2">
          <h3 className="text-sm font-medium">最近传输任务</h3>
          {transferJobs.length === 0 ? (
            <p className="text-sm text-muted-foreground">
              暂无后台导入导出任务
            </p>
          ) : (
            <ul className="flex flex-col gap-2">
              {transferJobs.map((job) => {
                const active = isJobActive(job.status)
                const retryable =
                  job.status === 'failed' || job.status === 'cancelled'
                return (
                  <li
                    key={job.id}
                    className="flex flex-col gap-2 rounded-lg border p-3 text-sm"
                  >
                    <div className="flex flex-wrap items-center gap-2">
                      <Badge variant="outline">
                        {JOB_KIND_LABELS[job.kind]}
                      </Badge>
                      <Badge variant={statusVariant(job.status)}>
                        {JOB_STATUS_LABELS[job.status]}
                      </Badge>
                      <span className="font-mono text-xs text-muted-foreground">
                        {job.id}
                      </span>
                      <span className="text-xs text-muted-foreground">
                        第 {job.attempt}/{job.max_attempts} 次尝试
                      </span>
                    </div>
                    <div className="flex items-center gap-2">
                      <div
                        role="progressbar"
                        aria-label={`传输任务 ${job.id} 进度`}
                        aria-valuemin={0}
                        aria-valuemax={100}
                        aria-valuenow={job.progress}
                        className="h-1.5 flex-1 overflow-hidden rounded bg-muted"
                      >
                        <div
                          className="h-full bg-primary transition-[width]"
                          style={{
                            width: `${Math.min(100, Math.max(0, job.progress))}%`,
                          }}
                        />
                      </div>
                      <span className="text-xs text-muted-foreground">
                        {job.progress}%
                      </span>
                    </div>
                    {job.error_message ? (
                      <p className="text-xs text-destructive">
                        {job.error_code
                          ? `${job.error_code}：${job.error_message}`
                          : job.error_message}
                      </p>
                    ) : null}
                    <div className="flex flex-wrap gap-1">
                      {active ? (
                        <Button
                          size="sm"
                          variant="outline"
                          aria-label={`取消传输任务 ${job.id}`}
                          disabled={
                            cancelMutation.isPending ||
                            job.cancel_requested
                          }
                          onClick={() => cancelJob(job.id)}
                        >
                          {job.cancel_requested ? '取消中…' : '取消'}
                        </Button>
                      ) : null}
                      {retryable && job.kind === 'question_export' ? (
                        <Button
                          size="sm"
                          variant="outline"
                          disabled={exportMutation.isPending}
                          onClick={() =>
                            exportMutation.mutate({
                              format: exportFormat,
                              filter,
                            })
                          }
                        >
                          重试导出
                        </Button>
                      ) : null}
                      {retryable && job.kind === 'question_import' ? (
                        <Button
                          size="sm"
                          variant="outline"
                          onClick={() => setImportOpen(true)}
                        >
                          重新导入
                        </Button>
                      ) : null}
                    </div>
                  </li>
                )
              })}
            </ul>
          )}
        </div>

        <div className="flex flex-col gap-2">
          <h3 className="text-sm font-medium">导出文件</h3>
          {exportsQuery.isPending ? (
            <p className="text-sm text-muted-foreground">导出文件加载中…</p>
          ) : exportsQuery.isError ? (
            <div className="flex items-center gap-2 text-sm text-destructive">
              <span>无法获取导出文件</span>
              <Button
                size="sm"
                variant="outline"
                onClick={() => void exportsQuery.refetch()}
              >
                重试
              </Button>
            </div>
          ) : exports.length === 0 ? (
            <p className="text-sm text-muted-foreground">暂无导出文件</p>
          ) : (
            <ul className="flex flex-col gap-2">
              {exports.map((item) => (
                <li
                  key={item.id}
                  className="flex flex-wrap items-center justify-between gap-2 rounded-lg border p-3 text-sm"
                >
                  <div className="min-w-0">
                    <p className="truncate font-medium">{item.filename}</p>
                    <p className="text-xs text-muted-foreground">
                      {formatBytes(item.size_bytes)} · {formatTime(item.created_at)}
                    </p>
                  </div>
                  <div className="flex gap-1">
                    <Button
                      size="sm"
                      variant="outline"
                      aria-label={`下载导出文件 ${item.filename}`}
                      disabled={downloadMutation.isPending}
                      onClick={() => downloadMutation.mutate(item)}
                    >
                      <Download data-icon="inline-start" />
                      下载
                    </Button>
                    <Button
                      size="sm"
                      variant="outline"
                      aria-label={`删除导出文件 ${item.filename}`}
                      disabled={deleteMutation.isPending}
                      onClick={() => deleteMutation.mutate(item.id)}
                    >
                      <Trash2 data-icon="inline-start" />
                      删除
                    </Button>
                  </div>
                </li>
              ))}
            </ul>
          )}
        </div>
      </div>

      {importOpen ? (
        <QuestionImportDialog
          open
          mode="async"
          banks={banks}
          onOpenChange={(open) => {
            if (!open) {
              setImportOpen(false)
            }
          }}
        />
      ) : null}
    </section>
  )
}
