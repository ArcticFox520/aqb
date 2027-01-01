import { useState } from 'react'
import { Plus } from 'lucide-react'
import { Link } from 'react-router-dom'
import { Badge } from '@/components/ui/badge'
import { Button, buttonVariants } from '@/components/ui/button'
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
import { useQuestionBanks } from '@/features/content/content-hooks'
import { useDocuments } from '@/features/documents/content-hooks'
import { useJob } from '@/features/jobs/content-hooks'
import { JOB_STATUS_LABELS } from '@/features/jobs/labels'
import type {
  Generation,
  GenerationFilter,
  GenerationStatus,
  GenerationTaskType,
} from '@/lib/contracts/ai'
import { useGenerations } from './content-hooks'
import {
  GENERATION_STATUS_LABELS,
  GENERATION_TASK_TYPE_LABELS,
} from './labels'

const DEFAULT_FILTER: GenerationFilter = {
  page: 1,
  page_size: 20,
}

const selectClassName =
  'h-8 w-full rounded-lg border border-input bg-transparent px-2.5 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30'

const taskTypeOptions: Array<[GenerationTaskType | '', string]> = [
  ['', '全部类型'],
  ['question_generation', '题目生成'],
  ['knowledge_extraction', '知识点提取'],
]

const statusOptions: Array<[GenerationStatus | '', string]> = [
  ['', '全部状态'],
  ['pending', '等待中'],
  ['running', '运行中'],
  ['succeeded', '已完成'],
  ['partial', '部分完成'],
  ['failed', '失败'],
  ['cancelled', '已取消'],
]

function asRecord(value: unknown): Record<string, unknown> | null {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null
}

function numberValue(record: Record<string, unknown>, key: string): number {
  const value = record[key]
  return typeof value === 'number' && Number.isFinite(value) ? value : 0
}

function formatTime(value: number): string {
  if (!value) {
    return '—'
  }
  return new Date(value).toLocaleString('zh-CN', { hour12: false })
}

function statusVariant(status: GenerationStatus) {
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

function resultSummary(generation: Generation): string {
  const result = asRecord(generation.result)
  if (!result) {
    return '—'
  }
  if (generation.task_type === 'knowledge_extraction') {
    return `分块 ${numberValue(result, 'chunks_succeeded')}/${numberValue(result, 'chunks_total')} · 新增 ${numberValue(result, 'created')} · 已存在 ${numberValue(result, 'existing')}`
  }
  const counts = asRecord(result.counts)
  const base = `生成 ${numberValue(result, 'generated')}`
  if (!counts) {
    return base
  }
  return `${base} · 待审 ${numberValue(counts, 'pending_review')} · 通过 ${numberValue(counts, 'approved')} · 驳回 ${numberValue(counts, 'rejected')}`
}

function GenerationRow({
  generation,
  bankName,
  documentName,
}: {
  generation: Generation
  bankName: string
  documentName: string
}) {
  const jobQuery = useJob(generation.job_id ?? undefined)
  const job = jobQuery.data

  return (
    <TableRow>
      <TableCell>
        <Badge variant="outline">
          {GENERATION_TASK_TYPE_LABELS[generation.task_type]}
        </Badge>
        <p className="mt-1 font-mono text-[10px] text-muted-foreground">
          {generation.id}
        </p>
      </TableCell>
      <TableCell>
        <Badge variant={statusVariant(generation.status)}>
          {GENERATION_STATUS_LABELS[generation.status]}
        </Badge>
      </TableCell>
      <TableCell>
        <p>{bankName}</p>
        {generation.document_id ? (
          <p className="text-xs text-muted-foreground">{documentName}</p>
        ) : null}
      </TableCell>
      <TableCell className="text-xs text-muted-foreground">
        {generation.provider_name ?? '—'} / {generation.model_name ?? '—'}
      </TableCell>
      <TableCell className="max-w-xs text-xs">
        {resultSummary(generation)}
      </TableCell>
      <TableCell>
        {generation.job_id ? (
          job ? (
            <div className="flex flex-col gap-1">
              <Badge
                variant={job.status === 'failed' ? 'destructive' : 'outline'}
              >
                {JOB_STATUS_LABELS[job.status]} · {job.progress}%
              </Badge>
              <div
                role="progressbar"
                aria-label={`生成 ${generation.id} 任务进度`}
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={job.progress}
                className="h-1.5 w-24 overflow-hidden rounded bg-muted"
              >
                <div
                  className="h-full bg-primary"
                  style={{
                    width: `${Math.min(100, Math.max(0, job.progress))}%`,
                  }}
                />
              </div>
            </div>
          ) : (
            <span className="text-xs text-muted-foreground">
              {jobQuery.isError ? '任务不可用' : '任务加载中…'}
            </span>
          )
        ) : (
          '—'
        )}
      </TableCell>
      <TableCell className="whitespace-nowrap text-xs text-muted-foreground">
        {formatTime(generation.created_at)}
      </TableCell>
      <TableCell>
        <Link
          to={`/generations/${generation.id}`}
          aria-label={`查看生成 ${generation.id}`}
          className={buttonVariants({ size: 'sm', variant: 'outline' })}
        >
          查看
        </Link>
      </TableCell>
    </TableRow>
  )
}

export function GenerationsPage() {
  const [filter, setFilter] = useState<GenerationFilter>(() => ({
    ...DEFAULT_FILTER,
  }))
  const generationsQuery = useGenerations(filter)
  const banksQuery = useQuestionBanks()
  const documentsQuery = useDocuments({ page: 1, page_size: 100 })
  const banks = banksQuery.data?.items ?? []
  const documents = documentsQuery.data?.items ?? []
  const generations = generationsQuery.data?.items ?? []
  const total = generationsQuery.data?.total ?? 0
  const page = filter.page ?? 1
  const pageSize = filter.page_size ?? 20
  const pageCount = Math.max(1, Math.ceil(total / pageSize))

  function updateFilter(patch: Partial<GenerationFilter>) {
    setFilter((previous) => ({ ...previous, ...patch, page: 1 }))
  }

  function bankName(bankId: string | null): string {
    if (bankId === null) {
      return '—'
    }
    return (
      banks.find((bank) => bank.id === bankId)?.name ?? bankId
    )
  }

  function documentName(documentId: string | null): string {
    if (documentId === null) {
      return '—'
    }
    return (
      documents.find((document) => document.id === documentId)?.title ??
      documentId
    )
  }

  return (
    <div className="mx-auto flex max-w-6xl flex-col gap-5">
      <header className="flex flex-col gap-3 sm:flex-row sm:items-end sm:justify-between">
        <div className="space-y-1">
          <p className="text-[11px] font-medium tracking-[0.22em] text-muted-foreground uppercase">
            Phase 4 · AI Generation
          </p>
          <h1 className="text-3xl font-semibold tracking-tight">生成记录</h1>
          <p className="max-w-2xl text-sm leading-6 text-muted-foreground">
            查看题目生成与知识点提取任务的状态、结果计数和最新任务进度。非终态任务会自动刷新。
          </p>
        </div>
        <Link
          to="/generate"
          className={buttonVariants({ size: 'default' })}
        >
          <Plus data-icon="inline-start" />
          新建生成
        </Link>
      </header>

      <section
        aria-label="生成筛选"
        className="grid gap-3 rounded-xl border bg-card p-4 md:grid-cols-2 xl:grid-cols-6"
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="generation-filter-task">任务类型</Label>
          <select
            id="generation-filter-task"
            className={selectClassName}
            value={filter.task_type ?? ''}
            onChange={(event) =>
              updateFilter({
                task_type:
                  event.target.value === ''
                    ? undefined
                    : (event.target.value as GenerationTaskType),
              })
            }
          >
            {taskTypeOptions.map(([value, label]) => (
              <option key={value || 'all'} value={value}>
                {label}
              </option>
            ))}
          </select>
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="generation-filter-status">状态</Label>
          <select
            id="generation-filter-status"
            className={selectClassName}
            value={filter.status ?? ''}
            onChange={(event) =>
              updateFilter({
                status:
                  event.target.value === ''
                    ? undefined
                    : (event.target.value as GenerationStatus),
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
          <Label htmlFor="generation-filter-bank">题库</Label>
          <select
            id="generation-filter-bank"
            className={selectClassName}
            value={filter.bank_id ?? ''}
            onChange={(event) =>
              updateFilter({
                bank_id:
                  event.target.value === ''
                    ? undefined
                    : event.target.value,
              })
            }
          >
            <option value="">全部题库</option>
            {banks.map((bank) => (
              <option key={bank.id} value={bank.id}>
                {bank.name}
              </option>
            ))}
          </select>
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="generation-filter-document">资料</Label>
          <select
            id="generation-filter-document"
            className={selectClassName}
            value={filter.document_id ?? ''}
            onChange={(event) =>
              updateFilter({
                document_id:
                  event.target.value === ''
                    ? undefined
                    : event.target.value,
              })
            }
          >
            <option value="">全部资料</option>
            {documents.map((document) => (
              <option key={document.id} value={document.id}>
                {document.title}
              </option>
            ))}
          </select>
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="generation-filter-page-size">每页条数</Label>
          <select
            id="generation-filter-page-size"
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
            共 {total} 条记录
          </span>
        </div>
      </section>

      <QueryState
        isLoading={generationsQuery.isPending}
        isError={generationsQuery.isError}
        error={generationsQuery.error}
        isEmpty={
          !generationsQuery.isPending &&
          !generationsQuery.isError &&
          total === 0
        }
        emptyTitle="暂无生成记录"
        emptyDescription="在 /generate 创建题目生成或知识点提取任务后，会在此显示状态与结果。"
        onRetry={() => void generationsQuery.refetch()}
      >
        <div className="flex flex-col gap-3">
          <div className="overflow-hidden rounded-xl border">
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>任务类型</TableHead>
                  <TableHead>状态</TableHead>
                  <TableHead>题库 / 资料</TableHead>
                  <TableHead>Provider / 模型</TableHead>
                  <TableHead>结果</TableHead>
                  <TableHead>最新任务</TableHead>
                  <TableHead>创建时间</TableHead>
                  <TableHead className="text-right">操作</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {generations.map((generation) => (
                  <GenerationRow
                    key={generation.id}
                    generation={generation}
                    bankName={bankName(generation.bank_id)}
                    documentName={documentName(generation.document_id)}
                  />
                ))}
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
    </div>
  )
}
