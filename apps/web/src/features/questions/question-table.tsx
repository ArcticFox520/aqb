import { useMemo } from 'react'
import {
  createColumnHelper,
  rowPaginationFeature,
  rowSortingFeature,
  tableFeatures,
  useTable,
  type PaginationState,
  type SortingState,
} from '@tanstack/react-table'
import { Link } from 'react-router-dom'
import { Badge } from '@/components/ui/badge'
import { Button, buttonVariants } from '@/components/ui/button'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import type {
  Difficulty,
  Question,
  QuestionFilter,
  QuestionSort,
  QuestionStatus,
  QuestionType,
  ReviewStatus,
  SortOrder,
} from '@/lib/contracts/content'

const features = tableFeatures({
  rowPaginationFeature,
  rowSortingFeature,
})
const helper = createColumnHelper<typeof features, Question>()

const typeLabels: Record<QuestionType, string> = {
  single_choice: '单选题',
  multiple_choice: '多选题',
  true_false: '判断题',
  fill_blank: '填空题',
  short_answer: '简答题',
  calculation: '计算题',
  comprehensive: '综合题',
}

const difficultyLabels: Record<Difficulty, string> = {
  easy: '简单',
  medium: '中等',
  hard: '困难',
}

const reviewLabels: Record<ReviewStatus, string> = {
  pending_review: '待审核',
  approved: '已通过',
  rejected: '已驳回',
}

const statusLabels: Record<QuestionStatus, string> = {
  active: '启用',
  archived: '已归档',
}

function formatTime(value: number): string {
  if (!value) {
    return '—'
  }
  return new Date(value).toLocaleString('zh-CN', { hour12: false })
}

function sortStateFor(
  filter: QuestionFilter,
): SortingState {
  if (filter.sort !== 'updated_at' && filter.sort !== 'difficulty') {
    return []
  }
  return [
    {
      id: filter.sort,
      desc: (filter.order ?? 'desc') === 'desc',
    },
  ]
}

interface QuestionTableProps {
  items: Question[]
  total: number
  filter: QuestionFilter
  onPageChange: (page: number, pageSize: number) => void
  onSortChange: (sort: QuestionSort, order: SortOrder) => void
  onArchive: (question: Question) => void
  onRestore: (question: Question) => void
}

export function QuestionTable({
  items,
  total,
  filter,
  onPageChange,
  onSortChange,
  onArchive,
  onRestore,
}: QuestionTableProps) {
  const columns = useMemo(
    () =>
      helper.columns([
        helper.accessor('stem', {
          header: '题干',
          cell: ({ row }) => (
            <Link
              to={`/questions/${row.original.id}`}
              className="font-medium underline-offset-4 hover:underline"
            >
              {row.original.stem}
            </Link>
          ),
        }),
        helper.accessor('type', {
          header: '题型',
          cell: ({ row }) => typeLabels[row.original.type],
        }),
        helper.accessor('difficulty', {
          header: '难度',
          cell: ({ row }) => difficultyLabels[row.original.difficulty],
        }),
        helper.accessor('review_status', {
          header: '审核',
          cell: ({ row }) => (
            <Badge
              variant={
                row.original.review_status === 'rejected'
                  ? 'destructive'
                  : row.original.review_status === 'pending_review'
                    ? 'outline'
                    : 'default'
              }
            >
              {reviewLabels[row.original.review_status]}
            </Badge>
          ),
        }),
        helper.accessor('status', {
          header: '状态',
          cell: ({ row }) => (
            <Badge
              variant={
                row.original.status === 'active' ? 'default' : 'outline'
              }
            >
              {statusLabels[row.original.status]}
            </Badge>
          ),
        }),
        helper.accessor('tags', {
          header: '标签',
          cell: ({ row }) =>
            row.original.tags.length === 0
              ? '—'
              : row.original.tags.map((tag) => tag.name).join('、'),
        }),
        helper.accessor('current_version_no', {
          header: '版本',
          cell: ({ row }) => `v${row.original.current_version_no}`,
        }),
        helper.accessor('updated_at', {
          header: '更新时间',
          cell: ({ row }) => formatTime(row.original.updated_at),
        }),
        helper.display({
          id: 'actions',
          header: '操作',
          cell: ({ row }) => {
            const question = row.original
            const deleted = question.deleted_at !== null
            return (
              <div className="flex justify-end gap-1">
                {deleted ? (
                  <Button
                    size="sm"
                    variant="outline"
                    aria-label={`恢复 ${question.stem}`}
                    onClick={() => onRestore(question)}
                  >
                    恢复
                  </Button>
                ) : (
                  <>
                    <Link
                      to={`/questions/${question.id}/edit`}
                      aria-label={`编辑 ${question.stem}`}
                      className={buttonVariants({
                        size: 'sm',
                        variant: 'outline',
                      })}
                    >
                      编辑
                    </Link>
                    <Button
                      size="sm"
                      variant="destructive"
                      aria-label={`归档 ${question.stem}`}
                      onClick={() => onArchive(question)}
                    >
                      归档
                    </Button>
                  </>
                )}
              </div>
            )
          },
        }),
      ]),
    [onArchive, onRestore],
  )

  const pagination: PaginationState = {
    pageIndex: Math.max(0, (filter.page ?? 1) - 1),
    pageSize: filter.page_size ?? 20,
  }
  const sorting = useMemo(() => sortStateFor(filter), [filter])

  const table = useTable({
    features,
    columns,
    data: items,
    manualPagination: true,
    manualSorting: true,
    rowCount: total,
    state: { pagination, sorting },
    onPaginationChange: (updater) => {
      const next =
        typeof updater === 'function' ? updater(pagination) : updater
      onPageChange(next.pageIndex + 1, next.pageSize)
    },
    onSortingChange: (updater) => {
      const next = typeof updater === 'function' ? updater(sorting) : updater
      if (next.length === 0) {
        onSortChange('created_at', 'desc')
        return
      }
      onSortChange(next[0].id as QuestionSort, next[0].desc ? 'desc' : 'asc')
    },
  })

  const pageCount = Math.max(1, table.getPageCount())

  return (
    <div className="flex flex-col gap-3">
      <div className="overflow-hidden rounded-xl border">
        <Table>
          <TableHeader>
            {table.getHeaderGroups().map((group) => (
              <TableRow key={group.id}>
                {group.headers.map((header) => (
                  <TableHead key={header.id}>
                    {header.isPlaceholder ? null : (
                      <table.FlexRender header={header} />
                    )}
                  </TableHead>
                ))}
              </TableRow>
            ))}
          </TableHeader>
          <TableBody>
            {table.getRowModel().rows.map((row) => (
              <TableRow key={row.id}>
                {row.getAllCells().map((cell) => (
                  <TableCell key={cell.id}>
                    <table.FlexRender cell={cell} />
                  </TableCell>
                ))}
              </TableRow>
            ))}
          </TableBody>
        </Table>
      </div>

      <div className="flex flex-wrap items-center justify-between gap-3 text-sm text-muted-foreground">
        <span>共 {total} 题</span>
        <div className="flex flex-wrap items-center gap-2">
          <label className="flex items-center gap-1.5">
            <span>每页</span>
            <select
              aria-label="每页条数"
              className="h-8 rounded-lg border border-input bg-transparent px-2 text-sm text-foreground outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30"
              value={pagination.pageSize}
              onChange={(event) =>
                onPageChange(1, Number(event.target.value))
              }
            >
              <option value={10}>10</option>
              <option value={20}>20</option>
              <option value={50}>50</option>
            </select>
          </label>
          <span>
            第 {pagination.pageIndex + 1} / {pageCount} 页
          </span>
          <Button
            size="sm"
            variant="outline"
            disabled={!table.getCanPreviousPage()}
            onClick={() => table.previousPage()}
          >
            上一页
          </Button>
          <Button
            size="sm"
            variant="outline"
            disabled={!table.getCanNextPage()}
            onClick={() => table.nextPage()}
          >
            下一页
          </Button>
        </div>
      </div>
    </div>
  )
}
