import { useEffect, useMemo, useState } from 'react'
import { zodResolver } from '@hookform/resolvers/zod'
import { Plus } from 'lucide-react'
import { useMutation } from '@tanstack/react-query'
import { useForm } from 'react-hook-form'
import { toast } from 'sonner'
import { z } from 'zod'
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
  useCategories,
  useContentInvalidation,
  useQuestionBanks,
} from '@/features/content/content-hooks'
import { TreeList } from '@/features/content/tree-list'
import { useAqbClient } from '@/lib/client-context'
import type {
  Category,
  CreateCategory,
  QuestionBank,
  UpdateCategory,
} from '@/lib/contracts/content'
import { buildTree, collectTreeIds } from '@/lib/tree'

const EMPTY_BANKS: QuestionBank[] = []
const EMPTY_CATEGORIES: Category[] = []

const selectClassName =
  'h-8 w-full rounded-lg border border-input bg-transparent px-2.5 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30'

const categoryFormSchema = z.object({
  name: z.string().trim().min(1, '分类名称不能为空'),
  description: z.string(),
  sort_order: z.string().regex(/^-?\d+$/, '排序必须是整数'),
  parent_id: z.string(),
})

type CategoryFormValues = z.infer<typeof categoryFormSchema>

function categoryDefaults(
  category: Category | null,
  parentPresetId: string | null,
): CategoryFormValues {
  if (category === null) {
    return {
      name: '',
      description: '',
      sort_order: '0',
      parent_id: parentPresetId ?? '',
    }
  }
  return {
    name: category.name,
    description: category.description ?? '',
    sort_order: String(category.sort_order),
    parent_id: category.parent_id ?? '',
  }
}

interface CategoryFormDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  bankId: string
  editing: Category | null
  parentPresetId: string | null
  categories: Category[]
}

function CategoryFormDialog({
  open,
  onOpenChange,
  bankId,
  editing,
  parentPresetId,
  categories,
}: CategoryFormDialogProps) {
  const client = useAqbClient()
  const invalidate = useContentInvalidation()
  const {
    register,
    handleSubmit,
    reset,
    setError,
    clearErrors,
    formState: { errors, isSubmitting },
  } = useForm<CategoryFormValues>({
    resolver: zodResolver(categoryFormSchema),
    defaultValues: categoryDefaults(editing, parentPresetId),
  })

  const createMutation = useMutation({
    mutationFn: (request: CreateCategory) =>
      client.categories.create(request),
  })
  const updateMutation = useMutation({
    mutationFn: ({ id, request }: { id: string; request: UpdateCategory }) =>
      client.categories.update(id, request),
  })

  useEffect(() => {
    if (open) {
      reset(categoryDefaults(editing, parentPresetId))
    }
  }, [editing, open, parentPresetId, reset])

  const pending =
    isSubmitting || createMutation.isPending || updateMutation.isPending

  const excluded = useMemo(
    () =>
      editing === null
        ? new Set<string>()
        : collectTreeIds(categories, editing.id),
    [categories, editing],
  )
  const parentOptions = useMemo(
    () => categories.filter((category) => !excluded.has(category.id)),
    [categories, excluded],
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
        toast.success('分类已创建')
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
        toast.success('分类已更新')
      }
      await invalidate.categories()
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
        ? '新建分类'
        : '新建子分类'
      : '编辑分类'

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
          <DialogDescription>
            分类属于当前题库；父级不能选择自身或其子分类。
          </DialogDescription>
        </DialogHeader>
        <form className="flex flex-col gap-3" onSubmit={submit}>
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="category-name">名称</Label>
            <Input id="category-name" {...register('name')} />
            {errors.name ? (
              <p className="text-xs text-destructive">{errors.name.message}</p>
            ) : null}
          </div>
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="category-description">描述</Label>
            <Textarea
              id="category-description"
              {...register('description')}
            />
          </div>
          <div className="grid gap-3 sm:grid-cols-2">
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="category-sort-order">排序</Label>
              <Input
                id="category-sort-order"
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
              <Label htmlFor="category-parent">上级分类</Label>
              <select
                id="category-parent"
                className={selectClassName}
                {...register('parent_id')}
              >
                <option value="">（根节点）</option>
                {parentOptions.map((category) => (
                  <option key={category.id} value={category.id}>
                    {category.name}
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

export function CategoriesPage() {
  const client = useAqbClient()
  const invalidate = useContentInvalidation()
  const banksQuery = useQuestionBanks()
  const banks = banksQuery.data?.items ?? EMPTY_BANKS
  const [selectedBankId, setSelectedBankId] = useState('')
  const effectiveBankId = banks.some((bank) => bank.id === selectedBankId)
    ? selectedBankId
    : (banks[0]?.id ?? '')

  const categoriesQuery = useCategories(effectiveBankId || undefined)
  const categories = categoriesQuery.data?.items ?? EMPTY_CATEGORIES
  const tree = useMemo(() => buildTree(categories), [categories])

  const [formOpen, setFormOpen] = useState(false)
  const [editing, setEditing] = useState<Category | null>(null)
  const [parentPresetId, setParentPresetId] = useState<string | null>(null)
  const [deleting, setDeleting] = useState<Category | null>(null)
  const [deleteError, setDeleteError] = useState<string | null>(null)

  const deleteMutation = useMutation({
    mutationFn: ({
      id,
      expectedRevision,
    }: {
      id: string
      expectedRevision: number
    }) => client.categories.delete(id, expectedRevision),
  })

  function openCreateRoot() {
    setEditing(null)
    setParentPresetId(null)
    setFormOpen(true)
  }

  function openCreateChild(category: Category) {
    setEditing(null)
    setParentPresetId(category.id)
    setFormOpen(true)
  }

  function openEdit(category: Category) {
    setEditing(category)
    setParentPresetId(category.parent_id)
    setFormOpen(true)
  }

  function openDelete(category: Category) {
    setDeleteError(null)
    setDeleting(category)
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
      await invalidate.categories()
      toast.success('分类已删除')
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
        <h1 className="text-3xl font-semibold tracking-tight">分类</h1>
        <p className="max-w-2xl text-sm leading-6 text-muted-foreground">
          按题库维护分类树；存在子分类或题目的分类会被删除保护拒绝。
        </p>
      </header>

      <QueryState
        isLoading={banksQuery.isPending}
        isError={banksQuery.isError}
        error={banksQuery.error}
        isEmpty={!banksQuery.isPending && !banksQuery.isError && banks.length === 0}
        emptyTitle="暂无题库"
        emptyDescription="请先在题库页面创建题库，再维护分类树。"
        onRetry={() => void banksQuery.refetch()}
      >
        <div className="flex flex-col gap-4">
          <div className="flex flex-wrap items-end gap-3">
            <div className="flex min-w-56 flex-col gap-1.5">
              <Label htmlFor="category-bank">题库</Label>
              <select
                id="category-bank"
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
            <Button
              onClick={openCreateRoot}
              disabled={effectiveBankId === ''}
            >
              <Plus data-icon="inline-start" />
              新建分类
            </Button>
          </div>

          <QueryState
            isLoading={categoriesQuery.isPending}
            isError={categoriesQuery.isError}
            error={categoriesQuery.error}
            isEmpty={
              !categoriesQuery.isPending &&
              !categoriesQuery.isError &&
              categories.length === 0
            }
            emptyTitle="暂无分类"
            emptyDescription="为当前题库创建第一个分类。"
            onRetry={() => void categoriesQuery.refetch()}
          >
            <TreeList
              roots={tree.roots}
              renderMeta={(category) =>
                category.description ? (
                  <span className="text-xs text-muted-foreground">
                    {category.description}
                  </span>
                ) : null
              }
              renderActions={(category) => (
                <>
                  <Button
                    size="sm"
                    variant="outline"
                    aria-label={`新建子分类 ${category.name}`}
                    onClick={() => openCreateChild(category)}
                  >
                    子分类
                  </Button>
                  <Button
                    size="sm"
                    variant="outline"
                    aria-label={`编辑 ${category.name}`}
                    onClick={() => openEdit(category)}
                  >
                    编辑
                  </Button>
                  <Button
                    size="sm"
                    variant="destructive"
                    aria-label={`删除 ${category.name}`}
                    onClick={() => openDelete(category)}
                  >
                    删除
                  </Button>
                </>
              )}
            />
          </QueryState>
        </div>
      </QueryState>

      {effectiveBankId === '' ? null : (
        <CategoryFormDialog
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
          categories={categories}
        />
      )}

      <DeleteConfirm
        open={deleting !== null}
        onOpenChange={(open) => {
          if (!open) {
            setDeleting(null)
            setDeleteError(null)
          }
        }}
        title="删除分类"
        description={
          deleting === null
            ? ''
            : `确认删除「${deleting.name}」？删除后不可恢复；存在子分类或题目时将被拒绝。`
        }
        pending={deleteMutation.isPending}
        error={deleteError}
        onConfirm={() => void confirmDelete()}
      />
    </div>
  )
}
