import { useEffect, useMemo, useState } from 'react'
import { zodResolver } from '@hookform/resolvers/zod'
import { Plus } from 'lucide-react'
import { useMutation } from '@tanstack/react-query'
import { useForm } from 'react-hook-form'
import { toast } from 'sonner'
import { z } from 'zod'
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
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Textarea } from '@/components/ui/textarea'
import { QueryState } from '@/components/query-state'
import { DeleteConfirm } from '@/features/content/delete-confirm'
import {
  contentErrorMessage,
  useContentInvalidation,
  useKnowledgePoints,
  useQuestionBanks,
} from '@/features/content/content-hooks'
import { TreeList } from '@/features/content/tree-list'
import { useAqbClient } from '@/lib/client-context'
import type {
  CreateKnowledgePoint,
  KnowledgePoint,
  KnowledgePointFilter,
  KnowledgeStatus,
  QuestionBank,
  UpdateKnowledgePoint,
} from '@/lib/contracts/content'
import { buildTree, collectTreeIds } from '@/lib/tree'

const EMPTY_BANKS: QuestionBank[] = []
const EMPTY_POINTS: KnowledgePoint[] = []

const selectClassName =
  'h-8 w-full rounded-lg border border-input bg-transparent px-2.5 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30'

const knowledgeFormSchema = z.object({
  name: z.string().trim().min(1, '知识点名称不能为空'),
  description: z.string(),
  sort_order: z.string().regex(/^-?\d+$/, '排序必须是整数'),
  parent_id: z.string(),
})

type KnowledgeFormValues = z.infer<typeof knowledgeFormSchema>

function knowledgeDefaults(
  point: KnowledgePoint | null,
  parentPresetId: string | null,
): KnowledgeFormValues {
  if (point === null) {
    return {
      name: '',
      description: '',
      sort_order: '0',
      parent_id: parentPresetId ?? '',
    }
  }
  return {
    name: point.name,
    description: point.description ?? '',
    sort_order: String(point.sort_order),
    parent_id: point.parent_id ?? '',
  }
}

interface KnowledgePointFormDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  bankId: string
  editing: KnowledgePoint | null
  parentPresetId: string | null
  points: KnowledgePoint[]
}

function KnowledgePointFormDialog({
  open,
  onOpenChange,
  bankId,
  editing,
  parentPresetId,
  points,
}: KnowledgePointFormDialogProps) {
  const client = useAqbClient()
  const invalidate = useContentInvalidation()
  const {
    register,
    handleSubmit,
    reset,
    setError,
    clearErrors,
    formState: { errors, isSubmitting },
  } = useForm<KnowledgeFormValues>({
    resolver: zodResolver(knowledgeFormSchema),
    defaultValues: knowledgeDefaults(editing, parentPresetId),
  })

  const createMutation = useMutation({
    mutationFn: (request: CreateKnowledgePoint) =>
      client.knowledgePoints.create(request),
  })
  const updateMutation = useMutation({
    mutationFn: ({
      id,
      request,
    }: {
      id: string
      request: UpdateKnowledgePoint
    }) => client.knowledgePoints.update(id, request),
  })

  useEffect(() => {
    if (open) {
      reset(knowledgeDefaults(editing, parentPresetId))
    }
  }, [editing, open, parentPresetId, reset])

  const pending =
    isSubmitting || createMutation.isPending || updateMutation.isPending

  const excluded = useMemo(
    () =>
      editing === null
        ? new Set<string>()
        : collectTreeIds(points, editing.id),
    [editing, points],
  )
  const parentOptions = useMemo(
    () =>
      points.filter(
        (point) =>
          point.status === 'active' && !excluded.has(point.id),
      ),
    [excluded, points],
  )

  const submit = handleSubmit(async (values) => {
    clearErrors('root.server')
    const parentId = values.parent_id === '' ? null : values.parent_id
    const description =
      values.description.trim() === '' ? null : values.description.trim()
    const sortOrder = Number(values.sort_order)
    try {
      if (editing === null) {
        await createMutation.mutateAsync({
          bank_id: bankId,
          name: values.name.trim(),
          description,
          sort_order: sortOrder,
          parent_id: parentId,
        })
        toast.success('知识点已创建')
      } else {
        await updateMutation.mutateAsync({
          id: editing.id,
          request: {
            expected_revision: editing.revision,
            name: values.name.trim(),
            description,
            sort_order: sortOrder,
            parent_id: parentId,
          },
        })
        toast.success('知识点已更新')
      }
      await invalidate.knowledgePoints()
      if (editing !== null) {
        await invalidate.questions()
      }
      onOpenChange(false)
    } catch (error) {
      const message = contentErrorMessage(error)
      setError('root.server', { type: 'server', message })
      toast.error(message)
    }
  })

  const title =
    editing === null
      ? parentPresetId === null
        ? '新建知识点'
        : '新建子知识点'
      : '编辑知识点'

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
          <DialogDescription>
            知识点属于当前题库；只有启用知识点可以移动，父级不能选择自身或其子知识点。
          </DialogDescription>
        </DialogHeader>
        <form className="flex flex-col gap-3" onSubmit={submit}>
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="knowledge-name">名称</Label>
            <Input id="knowledge-name" {...register('name')} />
            {errors.name ? (
              <p className="text-xs text-destructive">{errors.name.message}</p>
            ) : null}
          </div>
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="knowledge-description">描述</Label>
            <Textarea
              id="knowledge-description"
              {...register('description')}
            />
          </div>
          <div className="grid gap-3 sm:grid-cols-2">
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="knowledge-sort-order">排序</Label>
              <Input
                id="knowledge-sort-order"
                type="number"
                {...register('sort_order')}
              />
              {errors.sort_order ? (
                <p className="text-xs text-destructive">
                  {errors.sort_order.message}
                </p>
              ) : null}
            </div>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="knowledge-parent">上级知识点</Label>
              <select
                id="knowledge-parent"
                className={selectClassName}
                {...register('parent_id')}
              >
                <option value="">（根节点）</option>
                {parentOptions.map((point) => (
                  <option key={point.id} value={point.id}>
                    {point.name}
                  </option>
                ))}
              </select>
            </div>
          </div>
          {errors.root?.server ? (
            <p role="alert" className="text-sm text-destructive">
              {errors.root.server.message}
            </p>
          ) : null}
          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              onClick={() => onOpenChange(false)}
            >
              取消
            </Button>
            <Button type="submit" disabled={pending}>
              {pending ? '保存中…' : '保存'}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}

const mergeFormSchema = z.object({
  target_id: z.string().min(1, '请选择目标知识点'),
})

type MergeFormValues = z.infer<typeof mergeFormSchema>

interface MergeDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  source: KnowledgePoint | null
  points: KnowledgePoint[]
}

function MergeDialog({
  open,
  onOpenChange,
  source,
  points,
}: MergeDialogProps) {
  const client = useAqbClient()
  const invalidate = useContentInvalidation()
  const {
    register,
    handleSubmit,
    reset,
    setError,
    clearErrors,
    formState: { errors, isSubmitting },
  } = useForm<MergeFormValues>({
    resolver: zodResolver(mergeFormSchema),
    defaultValues: { target_id: '' },
  })

  const excluded = useMemo(
    () =>
      source === null ? new Set<string>() : collectTreeIds(points, source.id),
    [points, source],
  )
  const targets = useMemo(
    () =>
      points.filter(
        (point) =>
          point.status === 'active' &&
          source !== null &&
          point.bank_id === source.bank_id &&
          !excluded.has(point.id),
      ),
    [excluded, points, source],
  )

  useEffect(() => {
    if (open) {
      reset({ target_id: targets[0]?.id ?? '' })
    }
  }, [open, reset, source, targets])

  const mergeMutation = useMutation({
    mutationFn: ({
      sourceId,
      request,
    }: {
      sourceId: string
      request: {
        target_id: string
        source_expected_revision: number
        target_expected_revision: number
      }
    }) => client.knowledgePoints.merge(sourceId, request),
  })

  const pending = isSubmitting || mergeMutation.isPending

  const submit = handleSubmit(async (values) => {
    if (source === null) {
      return
    }
    const target = targets.find((point) => point.id === values.target_id)
    if (target === undefined) {
      setError('root.server', {
        type: 'server',
        message: '请选择目标知识点',
      })
      return
    }
    clearErrors('root.server')
    try {
      await mergeMutation.mutateAsync({
        sourceId: source.id,
        request: {
          target_id: target.id,
          source_expected_revision: source.revision,
          target_expected_revision: target.revision,
        },
      })
      await invalidate.knowledgePoints()
      await invalidate.questions()
      toast.success('知识点已合并')
      onOpenChange(false)
    } catch (error) {
      const message = contentErrorMessage(error)
      setError('root.server', { type: 'server', message })
      toast.error(message)
    }
  })

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>合并知识点</DialogTitle>
          <DialogDescription>
            合并后源知识点标记为已合并，题目关联会迁移到目标知识点；源知识点不可再作为目标。
          </DialogDescription>
        </DialogHeader>
        <form className="flex flex-col gap-3" onSubmit={submit}>
          <div className="rounded-lg border bg-muted/30 p-3 text-sm">
            <span className="text-muted-foreground">源知识点：</span>
            <span className="font-medium">{source?.name ?? '—'}</span>
          </div>
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="merge-target">目标知识点</Label>
            <select
              id="merge-target"
              className={selectClassName}
              {...register('target_id')}
              disabled={targets.length === 0}
            >
              {targets.map((point) => (
                <option key={point.id} value={point.id}>
                  {point.name}
                </option>
              ))}
              {targets.length === 0 ? (
                <option value="">没有可合并的目标知识点</option>
              ) : null}
            </select>
            {errors.target_id ? (
              <p className="text-xs text-destructive">
                {errors.target_id.message}
              </p>
            ) : null}
          </div>
          {errors.root?.server ? (
            <p role="alert" className="text-sm text-destructive">
              {errors.root.server.message}
            </p>
          ) : null}
          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              onClick={() => onOpenChange(false)}
            >
              取消
            </Button>
            <Button type="submit" disabled={pending || targets.length === 0}>
              {pending ? '合并中…' : '合并'}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}

const statusLabels: Record<KnowledgeStatus, string> = {
  active: '启用',
  merged: '已合并',
  archived: '已归档',
}

export function KnowledgePointsPage() {
  const client = useAqbClient()
  const invalidate = useContentInvalidation()
  const banksQuery = useQuestionBanks()
  const banks = banksQuery.data?.items ?? EMPTY_BANKS
  const [selectedBankId, setSelectedBankId] = useState('')
  const [statusFilter, setStatusFilter] = useState<KnowledgeStatus | 'all'>(
    'active',
  )
  const effectiveBankId = banks.some((bank) => bank.id === selectedBankId)
    ? selectedBankId
    : (banks[0]?.id ?? '')

  const filter = useMemo<KnowledgePointFilter>(
    () => ({
      bank_id: effectiveBankId || undefined,
      status: statusFilter === 'all' ? undefined : statusFilter,
      include_deleted: false,
    }),
    [effectiveBankId, statusFilter],
  )
  const pointsQuery = useKnowledgePoints(filter, effectiveBankId !== '')
  const points = pointsQuery.data?.items ?? EMPTY_POINTS
  const tree = useMemo(() => buildTree(points), [points])
  const roots = useMemo(
    () => [
      ...tree.roots,
      ...tree.orphans.map((item) => ({ item, children: [] })),
    ],
    [tree],
  )

  const [formOpen, setFormOpen] = useState(false)
  const [editing, setEditing] = useState<KnowledgePoint | null>(null)
  const [parentPresetId, setParentPresetId] = useState<string | null>(null)
  const [mergeSource, setMergeSource] = useState<KnowledgePoint | null>(null)
  const [deleting, setDeleting] = useState<KnowledgePoint | null>(null)
  const [deleteError, setDeleteError] = useState<string | null>(null)

  const deleteMutation = useMutation({
    mutationFn: ({
      id,
      expectedRevision,
    }: {
      id: string
      expectedRevision: number
    }) => client.knowledgePoints.delete(id, expectedRevision),
  })

  function openCreateRoot() {
    setEditing(null)
    setParentPresetId(null)
    setFormOpen(true)
  }

  function openCreateChild(point: KnowledgePoint) {
    setEditing(null)
    setParentPresetId(point.id)
    setFormOpen(true)
  }

  function openEdit(point: KnowledgePoint) {
    setEditing(point)
    setParentPresetId(point.parent_id)
    setFormOpen(true)
  }

  function openDelete(point: KnowledgePoint) {
    setDeleteError(null)
    setDeleting(point)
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
      await invalidate.knowledgePoints()
      toast.success('知识点已删除')
      setDeleting(null)
    } catch (error) {
      const message = contentErrorMessage(error)
      setDeleteError(message)
      toast.error(message)
    }
  }

  return (
    <div className="mx-auto flex max-w-6xl flex-col gap-6">
      <header className="space-y-1">
        <p className="text-[11px] font-medium tracking-[0.22em] text-muted-foreground uppercase">
          Phase 3 · Question Bank Core
        </p>
        <h1 className="text-3xl font-semibold tracking-tight">知识点</h1>
        <p className="max-w-2xl text-sm leading-6 text-muted-foreground">
          维护知识点树，支持合并、状态筛选与来源追踪；已合并或已归档知识点只读。
        </p>
      </header>

      <QueryState
        isLoading={banksQuery.isPending}
        isError={banksQuery.isError}
        error={banksQuery.error}
        isEmpty={!banksQuery.isPending && !banksQuery.isError && banks.length === 0}
        emptyTitle="暂无题库"
        emptyDescription="请先在题库页面创建题库，再维护知识点树。"
        onRetry={() => void banksQuery.refetch()}
      >
        <div className="flex flex-col gap-4">
          <div className="flex flex-wrap items-end gap-3">
            <div className="flex min-w-56 flex-col gap-1.5">
              <Label htmlFor="knowledge-bank">题库</Label>
              <select
                id="knowledge-bank"
                aria-label="题库"
                className={selectClassName}
                value={effectiveBankId}
                onChange={(event) => setSelectedBankId(event.target.value)}
              >
                {banks.map((bank) => (
                  <option key={bank.id} value={bank.id}>
                    {bank.name}
                  </option>
                ))}
              </select>
            </div>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="knowledge-status-filter">状态</Label>
              <select
                id="knowledge-status-filter"
                aria-label="状态筛选"
                className={selectClassName}
                value={statusFilter}
                onChange={(event) =>
                  setStatusFilter(
                    event.target.value as KnowledgeStatus | 'all',
                  )
                }
              >
                <option value="active">启用</option>
                <option value="merged">已合并</option>
                <option value="archived">已归档</option>
                <option value="all">全部状态</option>
              </select>
            </div>
            <Button
              onClick={openCreateRoot}
              disabled={effectiveBankId === ''}
            >
              <Plus data-icon="inline-start" />
              新建知识点
            </Button>
          </div>

          <QueryState
            isLoading={pointsQuery.isPending}
            isError={pointsQuery.isError}
            error={pointsQuery.error}
            isEmpty={
              !pointsQuery.isPending &&
              !pointsQuery.isError &&
              points.length === 0
            }
            emptyTitle="暂无知识点"
            emptyDescription="为当前题库创建第一个知识点。"
            onRetry={() => void pointsQuery.refetch()}
          >
            <TreeList
              roots={roots}
              renderMeta={(point) => (
                <>
                  <Badge variant="outline">
                    {statusLabels[point.status]}
                  </Badge>
                  {point.description ? (
                    <span className="text-xs text-muted-foreground">
                      {point.description}
                    </span>
                  ) : null}
                  {point.source_document_id ? (
                    <span className="text-xs text-muted-foreground">
                      来源资料: {point.source_document_id}
                    </span>
                  ) : null}
                  {point.source_page_numbers.length > 0 ? (
                    <span className="text-xs text-muted-foreground">
                      来源页码: {point.source_page_numbers.join(', ')}
                    </span>
                  ) : null}
                  {point.source_excerpt ? (
                    <span className="text-xs text-muted-foreground">
                      来源摘录: {point.source_excerpt}
                    </span>
                  ) : null}
                </>
              )}
              renderActions={(point) =>
                point.status === 'active' ? (
                  <>
                    <Button
                      size="sm"
                      variant="outline"
                      aria-label={`新建子知识点 ${point.name}`}
                      onClick={() => openCreateChild(point)}
                    >
                      子知识点
                    </Button>
                    <Button
                      size="sm"
                      variant="outline"
                      aria-label={`编辑 ${point.name}`}
                      onClick={() => openEdit(point)}
                    >
                      编辑
                    </Button>
                    <Button
                      size="sm"
                      variant="outline"
                      aria-label={`合并 ${point.name}`}
                      onClick={() => setMergeSource(point)}
                    >
                      合并
                    </Button>
                    <Button
                      size="sm"
                      variant="destructive"
                      aria-label={`删除 ${point.name}`}
                      onClick={() => openDelete(point)}
                    >
                      删除
                    </Button>
                  </>
                ) : (
                  <span className="text-xs text-muted-foreground">只读</span>
                )
              }
            />
          </QueryState>
        </div>
      </QueryState>

      {effectiveBankId === '' ? null : (
        <>
          <KnowledgePointFormDialog
            open={formOpen}
            onOpenChange={(open) => {
              setFormOpen(open)
              if (!open) {
                setEditing(null)
                setParentPresetId(null)
              }
            }}
            bankId={effectiveBankId}
            editing={editing}
            parentPresetId={parentPresetId}
            points={points}
          />
          <MergeDialog
            open={mergeSource !== null}
            onOpenChange={(open) => {
              if (!open) {
                setMergeSource(null)
              }
            }}
            source={mergeSource}
            points={points}
          />
        </>
      )}

      <DeleteConfirm
        open={deleting !== null}
        onOpenChange={(open) => {
          if (!open) {
            setDeleting(null)
            setDeleteError(null)
          }
        }}
        title="删除知识点"
        description={
          deleting === null
            ? ''
            : `确认删除「${deleting.name}」？删除后不可恢复；存在子知识点或题目引用时将被拒绝。`
        }
        pending={deleteMutation.isPending}
        error={deleteError}
        onConfirm={() => void confirmDelete()}
      />
    </div>
  )
}
