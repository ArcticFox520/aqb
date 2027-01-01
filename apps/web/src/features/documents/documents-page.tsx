import { useCallback, useState } from 'react'
import { Upload } from 'lucide-react'
import { Link } from 'react-router-dom'
import { Badge } from '@/components/ui/badge'
import { Button, buttonVariants } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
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
import { useQuestionBanks } from '@/features/content/content-hooks'
import type {
  Document,
  DocumentFilter,
  DocumentStatus,
} from '@/lib/contracts/documents'
import { useDocuments } from './content-hooks'
import { DocumentUploadDialog } from './document-upload-dialog'
import { DOCUMENT_STATUS_LABELS } from './labels'

const DEFAULT_FILTER: DocumentFilter = {
  page: 1,
  page_size: 20,
}

const EMPTY_DOCUMENTS: Document[] = []

const statusOptions: Array<[DocumentStatus | '', string]> = [
  ['', '全部状态'],
  ['uploaded', '已上传'],
  ['queued', '排队中'],
  ['parsing', '解析中'],
  ['parsed', '已解析'],
  ['partially_parsed', '部分解析'],
  ['failed', '失败'],
  ['cancelled', '已取消'],
]

const selectClassName =
  'h-8 w-full rounded-lg border border-input bg-transparent px-2.5 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30'

function formatTime(value: number): string {
  if (!value) {
    return '—'
  }
  return new Date(value).toLocaleString('zh-CN', { hour12: false })
}

function statusVariant(status: DocumentStatus) {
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

export function DocumentsPage() {
  const [filter, setFilter] = useState<DocumentFilter>(() => ({
    ...DEFAULT_FILTER,
  }))
  const [uploadOpen, setUploadOpen] = useState(false)
  const documentsQuery = useDocuments(filter)
  const banksQuery = useQuestionBanks()
  const banks = banksQuery.data?.items ?? []
  const documents = documentsQuery.data?.items ?? EMPTY_DOCUMENTS
  const total = documentsQuery.data?.total ?? 0
  const page = filter.page ?? 1
  const pageSize = filter.page_size ?? 20
  const pageCount = Math.max(1, Math.ceil(total / pageSize))

  const updateFilter = useCallback((patch: Partial<DocumentFilter>) => {
    setFilter((previous) => ({
      ...previous,
      ...patch,
      page: 1,
    }))
  }, [])

  return (
    <div className="mx-auto flex max-w-[1500px] flex-col gap-5">
      <header className="flex flex-col gap-3 sm:flex-row sm:items-end sm:justify-between">
        <div className="space-y-1">
          <p className="text-[11px] font-medium tracking-[0.22em] text-muted-foreground uppercase">
            Phase 4 · Documents
          </p>
          <h1 className="text-3xl font-semibold tracking-tight">资料</h1>
          <p className="max-w-2xl text-sm leading-6 text-muted-foreground">
            上传 PDF、Office 与图片资料，查看本地解析、OCR、分块和最新任务状态。
          </p>
        </div>
        <Button onClick={() => setUploadOpen(true)}>
          <Upload data-icon="inline-start" />
          上传资料
        </Button>
      </header>

      <section
        aria-label="资料筛选"
        className="grid gap-3 rounded-xl border bg-card p-4 md:grid-cols-2 xl:grid-cols-4"
      >
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="document-filter-q">搜索</Label>
          <Input
            id="document-filter-q"
            placeholder="标题、原始文件名"
            value={filter.q ?? ''}
            onChange={(event) =>
              updateFilter({
                q: event.target.value === '' ? undefined : event.target.value,
              })
            }
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="document-filter-status">状态</Label>
          <select
            id="document-filter-status"
            className={selectClassName}
            value={filter.status ?? ''}
            onChange={(event) =>
              updateFilter({
                status:
                  event.target.value === ''
                    ? undefined
                    : (event.target.value as DocumentStatus),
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
          <Label htmlFor="document-filter-bank">题库</Label>
          <select
            id="document-filter-bank"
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
        <div className="flex items-end">
          <label className="flex items-center gap-2 text-sm">
            <Checkbox
              aria-label="包含已删除"
              checked={filter.include_deleted ?? false}
              onCheckedChange={(checked) =>
                updateFilter({ include_deleted: Boolean(checked) })
              }
            />
            包含已删除
          </label>
        </div>
      </section>

      <QueryState
        isLoading={documentsQuery.isPending}
        isError={documentsQuery.isError}
        error={documentsQuery.error}
        isEmpty={
          !documentsQuery.isPending &&
          !documentsQuery.isError &&
          total === 0
        }
        emptyTitle="暂无资料"
        emptyDescription="上传资料后可在此查看解析状态、页数与页面内容。"
        onRetry={() => void documentsQuery.refetch()}
      >
        <div className="flex flex-col gap-3">
          <div className="overflow-hidden rounded-xl border">
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>标题</TableHead>
                  <TableHead>状态</TableHead>
                  <TableHead>页数</TableHead>
                  <TableHead>最新任务</TableHead>
                  <TableHead>更新时间</TableHead>
                  <TableHead className="text-right">操作</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {documents.map((document) => (
                  <TableRow key={document.id}>
                    <TableCell className="max-w-md">
                      <Link
                        to={`/documents/${document.id}`}
                        className="font-medium underline-offset-4 hover:underline"
                      >
                        {document.title}
                      </Link>
                      <p className="truncate text-xs text-muted-foreground">
                        {document.original_filename}
                      </p>
                    </TableCell>
                    <TableCell>
                      <Badge variant={statusVariant(document.status)}>
                        {DOCUMENT_STATUS_LABELS[document.status]}
                      </Badge>
                    </TableCell>
                    <TableCell>
                      {document.parsed_page_count} / {document.page_count}
                    </TableCell>
                    <TableCell>
                      {document.latest_job_id ? (
                        <span
                          className="font-mono text-xs"
                          title={document.latest_job_id}
                        >
                          {document.latest_job_id.slice(0, 8)}
                        </span>
                      ) : (
                        '—'
                      )}
                    </TableCell>
                    <TableCell>{formatTime(document.updated_at)}</TableCell>
                    <TableCell className="text-right">
                      <Link
                        to={`/documents/${document.id}`}
                        aria-label={`查看 ${document.title}`}
                        className={buttonVariants({
                          size: 'sm',
                          variant: 'outline',
                        })}
                      >
                        查看
                      </Link>
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </div>

          <div className="flex flex-wrap items-center justify-between gap-3 text-sm text-muted-foreground">
            <span>共 {total} 份资料</span>
            <div className="flex flex-wrap items-center gap-2">
              <label className="flex items-center gap-1.5">
                <span>每页</span>
                <select
                  aria-label="每页条数"
                  className="h-8 rounded-lg border border-input bg-transparent px-2 text-sm text-foreground outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30"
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
              </label>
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

      {uploadOpen ? (
        <DocumentUploadDialog
          open
          onOpenChange={setUploadOpen}
          banks={banks}
        />
      ) : null}
    </div>
  )
}
