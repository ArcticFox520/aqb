import { useEffect, useMemo, useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { Link, useNavigate, useParams } from 'react-router-dom'
import { toast } from 'sonner'
import { Badge } from '@/components/ui/badge'
import { Button, buttonVariants } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { QueryState } from '@/components/query-state'
import { DeleteConfirm } from '@/features/content/delete-confirm'
import {
  contentErrorMessage,
  useQuestionBanks,
} from '@/features/content/content-hooks'
import {
  isJobActive,
  useJob,
} from '@/features/jobs/content-hooks'
import { JOB_KIND_LABELS, JOB_STATUS_LABELS } from '@/features/jobs/labels'
import { useJobSubscription } from '@/features/jobs/use-job-subscription'
import type {
  DocumentParseRequest,
  DocumentStatus,
} from '@/lib/contracts/documents'
import type { JobStatus } from '@/lib/contracts/jobs'
import { queryKeys } from '@/lib/query-keys'
import {
  useDeleteDocument,
  useDocument,
  useDocumentCapabilities,
  useOcrDocument,
  useParseDocument,
} from './content-hooks'
import { DocumentPagesView } from './document-pages-view'
import { DOCUMENT_STATUS_LABELS } from './labels'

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
    return `${(value / 1024).toFixed(1)} KB`
  }
  return `${(value / (1024 * 1024)).toFixed(1)} MB`
}

function documentStatusVariant(status: DocumentStatus) {
  if (status === 'failed') {
    return 'destructive' as const
  }
  if (status === 'parsed') {
    return 'default' as const
  }
  if (status === 'partially_parsed') {
    return 'secondary' as const
  }
  return 'outline' as const
}

function jobStatusVariant(status: JobStatus) {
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

export function DocumentDetailPage() {
  const params = useParams<{ id: string }>()
  const id = params.id
  const navigate = useNavigate()
  const queryClient = useQueryClient()
  const documentQuery = useDocument(id)
  const document = documentQuery.data
  const banksQuery = useQuestionBanks()
  const banks = banksQuery.data?.items
  const capabilitiesQuery = useDocumentCapabilities()
  const watchedJobId = document?.latest_job_id ?? undefined
  const subscriptionMode = useJobSubscription(watchedJobId, {
    enabled: Boolean(watchedJobId),
    onTerminal: () => {
      void queryClient.invalidateQueries({
        queryKey: queryKeys.documents.all,
      })
    },
  })
  const jobQuery = useJob(watchedJobId, {
    poll: subscriptionMode !== 'subscribed',
  })
  const parseMutation = useParseDocument()
  const ocrMutation = useOcrDocument()
  const deleteMutation = useDeleteDocument()
  const [actionError, setActionError] = useState<string | null>(null)
  const [deleteOpen, setDeleteOpen] = useState(false)
  const [deleteError, setDeleteError] = useState<string | null>(null)
  const job = jobQuery.data
  const jobId = job?.id
  const jobTerminal = job !== undefined && !isJobActive(job.status)
  useEffect(() => {
    if (!jobTerminal) {
      return
    }
    void queryClient.invalidateQueries({
      queryKey: queryKeys.documents.all,
    })
  }, [jobId, jobTerminal, queryClient])
  const capabilities = capabilitiesQuery.data
  const bankName = useMemo(() => {
    if (!document) {
      return ''
    }
    if (document.bank_id === null) {
      return '未关联题库'
    }
    return (
      banks?.find((bank) => bank.id === document.bank_id)?.name ??
      document.bank_id
    )
  }, [banks, document])

  async function runParse(request: DocumentParseRequest) {
    if (!document) {
      return
    }
    setActionError(null)
    try {
      await parseMutation.mutateAsync({ id: document.id, request })
      toast.success('已创建解析任务')
    } catch (caught) {
      const message = contentErrorMessage(caught)
      setActionError(message)
      toast.error(message)
    }
  }

  async function runOcr() {
    if (!document) {
      return
    }
    setActionError(null)
    try {
      await ocrMutation.mutateAsync({ id: document.id, request: {} })
      toast.success('已创建 OCR 任务')
    } catch (caught) {
      const message = contentErrorMessage(caught)
      setActionError(message)
      toast.error(message)
    }
  }

  async function confirmDelete() {
    if (!document) {
      return
    }
    setDeleteError(null)
    try {
      await deleteMutation.mutateAsync(document.id)
      toast.success('资料已删除')
      setDeleteOpen(false)
      navigate('/documents')
    } catch (caught) {
      const message = contentErrorMessage(caught)
      setDeleteError(message)
      toast.error(message)
    }
  }

  return (
    <div className="mx-auto flex max-w-5xl flex-col gap-5">
      <header className="flex flex-col gap-3 sm:flex-row sm:items-end sm:justify-between">
        <div className="space-y-1">
          <p className="text-[11px] font-medium tracking-[0.22em] text-muted-foreground uppercase">
            Phase 4 · Documents
          </p>
          <h1 className="text-3xl font-semibold tracking-tight">资料详情</h1>
        </div>
        {document ? (
          <div className="flex flex-wrap items-center gap-2">
            <Button
              size="sm"
              variant="outline"
              disabled={parseMutation.isPending || ocrMutation.isPending}
              onClick={() => void runParse({})}
            >
              解析
            </Button>
            <Button
              size="sm"
              variant="outline"
              disabled={parseMutation.isPending || ocrMutation.isPending}
              onClick={() => void runParse({ force_ocr: true })}
            >
              强制 OCR
            </Button>
            <Button
              size="sm"
              variant="outline"
              disabled={parseMutation.isPending || ocrMutation.isPending}
              onClick={() => void runOcr()}
            >
              重新 OCR
            </Button>
            <Link
              to={`/generate?document_id=${encodeURIComponent(document.id)}&mode=extraction`}
              className={buttonVariants({ size: 'sm', variant: 'outline' })}
            >
              提取知识点
            </Link>
            <Link
              to={`/generate?document_id=${encodeURIComponent(document.id)}`}
              className={buttonVariants({ size: 'sm', variant: 'outline' })}
            >
              生成题目
            </Link>
            <Button
              size="sm"
              variant="destructive"
              disabled={deleteMutation.isPending}
              onClick={() => {
                setDeleteError(null)
                setDeleteOpen(true)
              }}
            >
              删除
            </Button>
          </div>
        ) : null}
      </header>

      {actionError ? (
        <p role="alert" className="text-sm text-destructive">
          {actionError}
        </p>
      ) : null}

      <QueryState
        isLoading={documentQuery.isPending}
        isError={documentQuery.isError}
        error={documentQuery.error}
        onRetry={() => void documentQuery.refetch()}
      >
        {document ? (
          <div className="flex flex-col gap-5">
            <Card>
              <CardHeader>
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="space-y-1">
                    <CardDescription>资料信息</CardDescription>
                    <CardTitle className="text-xl">
                      {document.title}
                    </CardTitle>
                  </div>
                  <Badge variant={documentStatusVariant(document.status)}>
                    {DOCUMENT_STATUS_LABELS[document.status]}
                  </Badge>
                </div>
              </CardHeader>
              <CardContent className="space-y-4">
                {document.error_message ? (
                  <p
                    role="alert"
                    className="rounded-lg border border-destructive/30 bg-destructive/5 p-3 text-sm text-destructive"
                  >
                    {document.error_message}
                  </p>
                ) : null}
                <dl className="grid gap-3 text-sm sm:grid-cols-2 lg:grid-cols-3">
                  <div>
                    <dt className="text-muted-foreground">原始文件</dt>
                    <dd className="break-all">{document.original_filename}</dd>
                  </div>
                  <div>
                    <dt className="text-muted-foreground">题库</dt>
                    <dd>{bankName}</dd>
                  </div>
                  <div>
                    <dt className="text-muted-foreground">类型</dt>
                    <dd>{document.mime_type}</dd>
                  </div>
                  <div>
                    <dt className="text-muted-foreground">大小</dt>
                    <dd>{formatBytes(document.size_bytes)}</dd>
                  </div>
                  <div>
                    <dt className="text-muted-foreground">页数</dt>
                    <dd>
                      {document.parsed_page_count} 成功 /{' '}
                      {document.page_count} 总计
                    </dd>
                  </div>
                  <div>
                    <dt className="text-muted-foreground">OCR 页数</dt>
                    <dd>{document.ocr_page_count}</dd>
                  </div>
                  <div>
                    <dt className="text-muted-foreground">分块数</dt>
                    <dd>{document.chunk_count}</dd>
                  </div>
                  <div>
                    <dt className="text-muted-foreground">创建时间</dt>
                    <dd>{formatTime(document.created_at)}</dd>
                  </div>
                  <div>
                    <dt className="text-muted-foreground">更新时间</dt>
                    <dd>{formatTime(document.updated_at)}</dd>
                  </div>
                </dl>
              </CardContent>
            </Card>

            <Card>
              <CardHeader>
                <CardTitle className="flex items-center gap-2">
                  最新任务
                  {job ? (
                    <Badge variant={jobStatusVariant(job.status)}>
                      {JOB_STATUS_LABELS[job.status]}
                    </Badge>
                  ) : null}
                </CardTitle>
                <CardDescription>
                  {document.latest_job_id
                    ? `任务 ${document.latest_job_id}`
                    : '尚未触发解析或 OCR 任务'}
                </CardDescription>
              </CardHeader>
              <CardContent>
                {document.latest_job_id === null ? (
                  <p className="text-sm text-muted-foreground">
                    触发解析或 OCR 后，这里会显示任务进度。
                  </p>
                ) : jobQuery.isPending ? (
                  <p className="text-sm text-muted-foreground">
                    任务加载中…
                  </p>
                ) : jobQuery.isError ? (
                  <p className="text-sm text-destructive">
                    无法获取任务状态
                  </p>
                ) : job ? (
                  <div className="flex flex-col gap-2">
                    <div className="flex flex-wrap items-center gap-2 text-sm">
                      <Badge variant="outline">
                        {JOB_KIND_LABELS[job.kind]}
                      </Badge>
                      <span className="text-muted-foreground">
                        进度 {job.progress}% · 第 {job.attempt}/
                        {job.max_attempts} 次尝试
                      </span>
                    </div>
                    <div
                      role="progressbar"
                      aria-label="最新任务进度"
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
                      <p className="text-sm text-destructive">
                        {job.error_message}
                      </p>
                    ) : null}
                  </div>
                ) : null}
              </CardContent>
            </Card>

            <Card>
              <CardHeader>
                <CardTitle>解析引擎</CardTitle>
                <CardDescription>
                  Poppler / Tesseract 与 OCR 语言诊断（只读）
                </CardDescription>
              </CardHeader>
              <CardContent>
                {capabilitiesQuery.isPending ? (
                  <p className="text-sm text-muted-foreground">加载中…</p>
                ) : capabilitiesQuery.isError ? (
                  <p className="text-sm text-muted-foreground">
                    无法获取解析引擎状态
                  </p>
                ) : capabilities ? (
                  <div className="flex flex-wrap items-center gap-2 text-sm">
                    <Badge
                      variant={
                        capabilities.poppler.available
                          ? 'default'
                          : 'destructive'
                      }
                    >
                      Poppler：
                      {capabilities.poppler.available ? '可用' : '不可用'}
                    </Badge>
                    <Badge
                      variant={
                        capabilities.tesseract.available
                          ? 'default'
                          : 'destructive'
                      }
                    >
                      Tesseract：
                      {capabilities.tesseract.available ? '可用' : '不可用'}
                    </Badge>
                    <span className="text-muted-foreground">
                      OCR 语言：
                      {capabilities.ocr_languages.length > 0
                        ? capabilities.ocr_languages.join(', ')
                        : '—'}
                    </span>
                  </div>
                ) : null}
              </CardContent>
            </Card>

            <DocumentPagesView documentId={document.id} />
          </div>
        ) : null}
      </QueryState>

      <DeleteConfirm
        open={deleteOpen}
        onOpenChange={(open) => {
          if (!open) {
            setDeleteOpen(false)
            setDeleteError(null)
          }
        }}
        title="删除资料"
        description={
          document
            ? `确认删除「${document.title}」？进行中的解析或 OCR 任务会被取消，删除后默认列表不可见。`
            : ''
        }
        confirmLabel="删除"
        pending={deleteMutation.isPending}
        error={deleteError}
        onConfirm={() => void confirmDelete()}
      />
    </div>
  )
}
