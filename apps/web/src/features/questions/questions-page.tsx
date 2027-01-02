import { useCallback, useState } from 'react'
import { Download, Plus, Upload } from 'lucide-react'
import { useMutation } from '@tanstack/react-query'
import { Link } from 'react-router-dom'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import { Label } from '@/components/ui/label'
import { QueryState } from '@/components/query-state'
import { DeleteConfirm } from '@/features/content/delete-confirm'
import {
  contentErrorMessage,
  useCategories,
  useContentInvalidation,
  useQuestionBanks,
  useQuestions,
  useTags,
} from '@/features/content/content-hooks'
import { useAqbClient } from '@/lib/client-context'
import type {
  Category,
  ExportFormat,
  Question,
  QuestionBank,
  QuestionFilter,
  QuestionSort,
  QuestionTag,
  SortOrder,
} from '@/lib/contracts/content'
import { saveExportFile } from '@/lib/download'
import { QuestionFilters } from './question-filters'
import { QuestionImportDialog } from './question-import-dialog'
import { QuestionTable } from './question-table'
import { QuestionTagManagerDialog } from './tag-manager-dialog'
import { QuestionTransferPanel } from './question-transfer-panel'

const EMPTY_QUESTIONS: Question[] = []
const EMPTY_BANKS: QuestionBank[] = []
const EMPTY_CATEGORIES: Category[] = []
const EMPTY_TAGS: QuestionTag[] = []

const DEFAULT_QUESTION_FILTER: QuestionFilter = {
  include_subcategories: true,
  review_status: 'approved',
  status: 'active',
  include_deleted: false,
  sort: 'created_at',
  order: 'desc',
  page: 1,
  page_size: 20,
}

const selectClassName =
  'h-8 rounded-lg border border-input bg-transparent px-2.5 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30'

export function QuestionsPage() {
  const client = useAqbClient()
  const invalidate = useContentInvalidation()
  const [filter, setFilter] = useState<QuestionFilter>(() => ({
    ...DEFAULT_QUESTION_FILTER,
  }))

  const questionsQuery = useQuestions(filter)
  const banksQuery = useQuestionBanks()
  const banks = banksQuery.data?.items ?? EMPTY_BANKS
  const categoriesQuery = useCategories(filter.bank_id ?? undefined)
  const categories = categoriesQuery.data?.items ?? EMPTY_CATEGORIES
  const tagsQuery = useTags()
  const tags = tagsQuery.data?.items ?? EMPTY_TAGS

  const items = questionsQuery.data?.items ?? EMPTY_QUESTIONS
  const total = questionsQuery.data?.total ?? 0

  const [tagManagerOpen, setTagManagerOpen] = useState(false)
  const [importOpen, setImportOpen] = useState(false)
  const [exportFormat, setExportFormat] = useState<ExportFormat>('json')
  const [exportMessage, setExportMessage] = useState<string | null>(null)
  const [exportError, setExportError] = useState<string | null>(null)
  const [archiving, setArchiving] = useState<Question | null>(null)
  const [archiveError, setArchiveError] = useState<string | null>(null)

  const archiveMutation = useMutation({
    mutationFn: ({
      id,
      expectedRevision,
    }: {
      id: string
      expectedRevision: number
    }) => client.questions.delete(id, expectedRevision),
  })
  const exportMutation = useMutation({
    mutationFn: (request: {
      format: ExportFormat
      filter: QuestionFilter
    }) => client.questions.export(request),
  })

  const updateFilter = useCallback((patch: Partial<QuestionFilter>) => {
    setFilter((previous) => ({
      ...previous,
      ...patch,
      page: 1,
    }))
  }, [])

  const handlePageChange = useCallback((page: number, pageSize: number) => {
    setFilter((previous) => ({
      ...previous,
      page,
      page_size: pageSize,
    }))
  }, [])

  const handleSortChange = useCallback(
    (sort: QuestionSort, order: SortOrder) => {
      setFilter((previous) => ({
        ...previous,
        sort,
        order,
        page: 1,
      }))
    },
    [],
  )

  const openArchive = useCallback((question: Question) => {
    setArchiveError(null)
    setArchiving(question)
  }, [])

  const restoreQuestion = useCallback(
    async (question: Question) => {
      try {
        await client.questions.restore(question.id, question.revision)
        await invalidate.questions()
        toast.success('题目已恢复')
      } catch (error) {
        toast.error(contentErrorMessage(error))
      }
    },
    [client, invalidate],
  )

  async function confirmArchive() {
    if (archiving === null) {
      return
    }
    setArchiveError(null)
    try {
      await archiveMutation.mutateAsync({
        id: archiving.id,
        expectedRevision: archiving.revision,
      })
      await invalidate.questions()
      toast.success('题目已归档')
      setArchiving(null)
    } catch (error) {
      const message = contentErrorMessage(error)
      setArchiveError(message)
      toast.error(message)
    }
  }

  async function handleExport() {
    setExportError(null)
    setExportMessage(null)
    try {
      const exportFile = await exportMutation.mutateAsync({
        format: exportFormat,
        filter,
      })
      const saved = await saveExportFile(exportFile)
      setExportMessage(`已导出：${saved.filename}`)
      toast.success(`导出已保存：${saved.filename}`)
    } catch (error) {
      const message = contentErrorMessage(error)
      setExportError(message)
      toast.error(message)
    }
  }

  return (
    <div className="mx-auto flex max-w-[1500px] flex-col gap-5">
      <header className="flex flex-col gap-3 xl:flex-row xl:items-end xl:justify-between">
        <div className="space-y-1">
          <p className="text-[11px] font-medium tracking-[0.22em] text-muted-foreground uppercase">
            Phase 3 · Question Bank Core
          </p>
          <h1 className="text-3xl font-semibold tracking-tight">题目</h1>
          <p className="max-w-2xl text-sm leading-6 text-muted-foreground">
            按题库、分类、标签、题型与审核状态筛选题目；列表、分页和排序均由服务端处理。
          </p>
        </div>
        <div className="flex flex-wrap items-end gap-2">
          <Button
            variant="outline"
            onClick={() => setTagManagerOpen(true)}
          >
            标签管理
          </Button>
          <Button variant="outline" onClick={() => setImportOpen(true)}>
            <Upload data-icon="inline-start" />
            导入
          </Button>
          <div className="flex items-center gap-1.5">
            <Label htmlFor="question-export-format">导出格式</Label>
            <select
              id="question-export-format"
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
            disabled={exportMutation.isPending}
            onClick={() => void handleExport()}
          >
            <Download data-icon="inline-start" />
            {exportMutation.isPending ? '导出中…' : '导出'}
          </Button>
          <Button nativeButton={false} render={<Link to="/questions/new" />}>
            <Plus data-icon="inline-start" />
            新建题目
          </Button>
        </div>
      </header>

      <QuestionTransferPanel banks={banks} filter={filter} />

      {exportMessage ? (
        <p role="status" className="text-sm text-muted-foreground">
          {exportMessage}
        </p>
      ) : null}
      {exportError ? (
        <p role="alert" className="text-sm text-destructive">
          {exportError}
        </p>
      ) : null}

      <QuestionFilters
        filter={filter}
        banks={banks}
        categories={categories}
        tags={tags}
        onChange={updateFilter}
      />

      <QueryState
        isLoading={questionsQuery.isPending}
        isError={questionsQuery.isError}
        error={questionsQuery.error}
        isEmpty={
          !questionsQuery.isPending &&
          !questionsQuery.isError &&
          total === 0
        }
        emptyTitle="暂无题目"
        emptyDescription="调整筛选条件，或创建、导入题目。"
        onRetry={() => void questionsQuery.refetch()}
      >
        <QuestionTable
          items={items}
          total={total}
          filter={filter}
          onPageChange={handlePageChange}
          onSortChange={handleSortChange}
          onArchive={openArchive}
          onRestore={restoreQuestion}
        />
      </QueryState>

      {importOpen ? (
        <QuestionImportDialog
          open
          onOpenChange={(open) => {
            if (!open) {
              setImportOpen(false)
            }
          }}
          banks={banks}
        />
      ) : null}
      {tagManagerOpen ? (
        <QuestionTagManagerDialog
          open
          onOpenChange={(open) => {
            if (!open) {
              setTagManagerOpen(false)
            }
          }}
        />
      ) : null}

      <DeleteConfirm
        open={archiving !== null}
        onOpenChange={(open) => {
          if (!open) {
            setArchiving(null)
            setArchiveError(null)
          }
        }}
        title="归档题目"
        description={
          archiving === null
            ? ''
            : `确认归档「${archiving.stem}」？归档后默认列表不可见，可在“包含已删除”筛选中恢复。`
        }
        confirmLabel="归档"
        pending={archiveMutation.isPending}
        error={archiveError}
        onConfirm={() => void confirmArchive()}
      />
    </div>
  )
}
