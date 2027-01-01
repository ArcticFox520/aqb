import { useState } from 'react'
import { Plus } from 'lucide-react'
import { useMutation } from '@tanstack/react-query'
import { toast } from 'sonner'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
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
import { DeleteConfirm } from '@/features/content/delete-confirm'
import {
  contentErrorMessage,
  useContentInvalidation,
  useQuestionBanks,
} from '@/features/content/content-hooks'
import { useAqbClient } from '@/lib/client-context'
import type { BankStatus, QuestionBank } from '@/lib/contracts/content'
import { QuestionBankFormDialog } from './question-bank-form-dialog'

const selectClassName =
  'h-8 rounded-lg border border-input bg-transparent px-2.5 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30'

export function QuestionBanksPage() {
  const client = useAqbClient()
  const invalidate = useContentInvalidation()
  const [status, setStatus] = useState<'all' | BankStatus>('all')
  const banksQuery = useQuestionBanks(status === 'all' ? undefined : status)
  const banks = banksQuery.data?.items ?? []

  const [formOpen, setFormOpen] = useState(false)
  const [editing, setEditing] = useState<QuestionBank | null>(null)
  const [deleting, setDeleting] = useState<QuestionBank | null>(null)
  const [deleteError, setDeleteError] = useState<string | null>(null)

  const deleteMutation = useMutation({
    mutationFn: ({
      id,
      expectedRevision,
    }: {
      id: string
      expectedRevision: number
    }) => client.questionBanks.delete(id, expectedRevision),
  })

  function openCreate() {
    setEditing(null)
    setFormOpen(true)
  }

  function openEdit(bank: QuestionBank) {
    setEditing(bank)
    setFormOpen(true)
  }

  function openDelete(bank: QuestionBank) {
    setDeleteError(null)
    setDeleting(bank)
  }

  async function confirmDelete() {
    if (deleting === null) {
      return
    }
    setDeleteError(null)
    try {
      await deleteMutation.mutateAsync({
        id: deleting.id,
        expectedRevision: deleting.revision,
      })
      await invalidate.banks()
      toast.success('题库已删除')
      setDeleting(null)
    } catch (error) {
      const message = contentErrorMessage(error)
      setDeleteError(message)
      toast.error(message)
    }
  }

  return (
    <div className="mx-auto flex max-w-6xl flex-col gap-6">
      <header className="flex flex-col gap-3 sm:flex-row sm:items-end sm:justify-between">
        <div className="space-y-1">
          <p className="text-[11px] font-medium tracking-[0.22em] text-muted-foreground uppercase">
            Phase 3 · Question Bank Core
          </p>
          <h1 className="text-3xl font-semibold tracking-tight">题库</h1>
          <p className="max-w-2xl text-sm leading-6 text-muted-foreground">
            管理题库名称、描述、排序与启用状态。存在分类或题目的题库会被删除保护拒绝。
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Label htmlFor="bank-status-filter">状态</Label>
          <select
            id="bank-status-filter"
            aria-label="状态筛选"
            className={selectClassName}
            value={status}
            onChange={(event) =>
              setStatus(event.target.value as 'all' | BankStatus)
            }
          >
            <option value="all">全部状态</option>
            <option value="active">启用</option>
            <option value="archived">归档</option>
          </select>
          <Button onClick={openCreate}>
            <Plus data-icon="inline-start" />
            新建题库
          </Button>
        </div>
      </header>

      <QueryState
        isLoading={banksQuery.isPending}
        isError={banksQuery.isError}
        error={banksQuery.error}
        isEmpty={!banksQuery.isPending && !banksQuery.isError && banks.length === 0}
        emptyTitle="暂无题库"
        emptyDescription="创建第一个题库开始管理题目。"
        onRetry={() => void banksQuery.refetch()}
      >
        <div className="rounded-xl border">
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>名称</TableHead>
                <TableHead>描述</TableHead>
                <TableHead>排序</TableHead>
                <TableHead>状态</TableHead>
                <TableHead className="text-right">操作</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {banks.map((bank) => (
                <TableRow key={bank.id}>
                  <TableCell className="font-medium">{bank.name}</TableCell>
                  <TableCell className="max-w-xs truncate text-muted-foreground">
                    {bank.description ?? '—'}
                  </TableCell>
                  <TableCell>{bank.sort_order}</TableCell>
                  <TableCell>
                    <Badge
                      variant={bank.status === 'active' ? 'default' : 'outline'}
                    >
                      {bank.status === 'active' ? '启用' : '归档'}
                    </Badge>
                  </TableCell>
                  <TableCell>
                    <div className="flex justify-end gap-1">
                      <Button
                        size="sm"
                        variant="outline"
                        aria-label={`编辑 ${bank.name}`}
                        onClick={() => openEdit(bank)}
                      >
                        编辑
                      </Button>
                      <Button
                        size="sm"
                        variant="destructive"
                        aria-label={`删除 ${bank.name}`}
                        onClick={() => openDelete(bank)}
                      >
                        删除
                      </Button>
                    </div>
                  </TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        </div>
      </QueryState>

      <QuestionBankFormDialog
        open={formOpen}
        onOpenChange={(open) => {
          setFormOpen(open)
          if (!open) {
            setEditing(null)
          }
        }}
        bank={editing}
      />

      <DeleteConfirm
        open={deleting !== null}
        onOpenChange={(open) => {
          if (!open) {
            setDeleting(null)
            setDeleteError(null)
          }
        }}
        title="删除题库"
        description={
          deleting === null
            ? ''
            : `确认删除「${deleting.name}」？删除后不可恢复；题库仍有分类或题目时将被拒绝。`
        }
        pending={deleteMutation.isPending}
        error={deleteError}
        onConfirm={() => void confirmDelete()}
      />
    </div>
  )
}
