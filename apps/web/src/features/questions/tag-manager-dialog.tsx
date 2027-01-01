import { useState } from 'react'
import { useMutation } from '@tanstack/react-query'
import { toast } from 'sonner'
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
import { QueryState } from '@/components/query-state'
import { DeleteConfirm } from '@/features/content/delete-confirm'
import {
  contentErrorMessage,
  useContentInvalidation,
  useTags,
} from '@/features/content/content-hooks'
import { useAqbClient } from '@/lib/client-context'
import type { CreateTag, QuestionTag, UpdateTag } from '@/lib/contracts/content'

interface QuestionTagManagerDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
}

export function QuestionTagManagerDialog({
  open,
  onOpenChange,
}: QuestionTagManagerDialogProps) {
  const client = useAqbClient()
  const invalidate = useContentInvalidation()
  const tagsQuery = useTags()
  const tags = tagsQuery.data?.items ?? []
  const [newName, setNewName] = useState('')
  const [createError, setCreateError] = useState<string | null>(null)
  const [editingId, setEditingId] = useState<string | null>(null)
  const [editingName, setEditingName] = useState('')
  const [renameError, setRenameError] = useState<string | null>(null)
  const [deleting, setDeleting] = useState<QuestionTag | null>(null)
  const [deleteError, setDeleteError] = useState<string | null>(null)

  const createMutation = useMutation({
    mutationFn: (request: CreateTag) => client.tags.create(request),
  })
  const updateMutation = useMutation({
    mutationFn: ({ id, request }: { id: string; request: UpdateTag }) =>
      client.tags.update(id, request),
  })
  const deleteMutation = useMutation({
    mutationFn: ({
      id,
      expectedRevision,
    }: {
      id: string
      expectedRevision: number
    }) => client.tags.delete(id, expectedRevision),
  })

  async function createTag() {
    const name = newName.trim()
    if (name === '') {
      setCreateError('标签名称不能为空')
      return
    }
    setCreateError(null)
    try {
      await createMutation.mutateAsync({ name })
      setNewName('')
      await invalidate.tags()
      await invalidate.questions()
      toast.success('标签已创建')
    } catch (error) {
      const message = contentErrorMessage(error)
      setCreateError(message)
      toast.error(message)
    }
  }

  function startRename(tag: QuestionTag) {
    setEditingId(tag.id)
    setEditingName(tag.name)
    setRenameError(null)
  }

  function cancelRename() {
    setEditingId(null)
    setEditingName('')
    setRenameError(null)
  }

  async function saveRename(tag: QuestionTag) {
    const name = editingName.trim()
    if (name === '') {
      setRenameError('标签名称不能为空')
      return
    }
    setRenameError(null)
    try {
      await updateMutation.mutateAsync({
        id: tag.id,
        request: { expected_revision: tag.revision, name },
      })
      cancelRename()
      await invalidate.tags()
      await invalidate.questions()
      toast.success('标签已重命名')
    } catch (error) {
      const message = contentErrorMessage(error)
      setRenameError(message)
      toast.error(message)
    }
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
      await invalidate.tags()
      await invalidate.questions()
      toast.success('标签已删除')
      setDeleting(null)
    } catch (error) {
      const message = contentErrorMessage(error)
      setDeleteError(message)
      toast.error(message)
    }
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-xl">
        <DialogHeader>
          <DialogTitle>标签管理</DialogTitle>
          <DialogDescription>
            标签用于题目筛选与组织。删除为软删除，会清理当前题目关联，但历史版本中的标签快照仍保留。
          </DialogDescription>
        </DialogHeader>

        <form
          className="flex items-end gap-2"
          onSubmit={(event) => {
            event.preventDefault()
            void createTag()
          }}
        >
          <div className="flex flex-1 flex-col gap-1.5">
            <Label htmlFor="tag-create-name">新标签名称</Label>
            <Input
              id="tag-create-name"
              value={newName}
              onChange={(event) => setNewName(event.target.value)}
            />
          </div>
          <Button type="submit" disabled={createMutation.isPending}>
            {createMutation.isPending ? '添加中…' : '添加标签'}
          </Button>
        </form>
        {createError ? (
          <p role="alert" className="text-sm text-destructive">
            {createError}
          </p>
        ) : null}

        <QueryState
          isLoading={tagsQuery.isPending}
          isError={tagsQuery.isError}
          error={tagsQuery.error}
          isEmpty={
            !tagsQuery.isPending && !tagsQuery.isError && tags.length === 0
          }
          emptyTitle="暂无标签"
          emptyDescription="创建第一个标签用于组织题目。"
          onRetry={() => void tagsQuery.refetch()}
        >
          <ul className="flex max-h-80 flex-col gap-2 overflow-y-auto">
            {tags.map((tag) => (
              <li
                key={tag.id}
                className="flex flex-wrap items-center gap-2 rounded-lg border px-3 py-2"
              >
                {editingId === tag.id ? (
                  <>
                    <Input
                      aria-label="标签名称"
                      className="min-w-40 flex-1"
                      value={editingName}
                      onChange={(event) => setEditingName(event.target.value)}
                    />
                    <Button
                      size="sm"
                      disabled={updateMutation.isPending}
                      onClick={() => void saveRename(tag)}
                    >
                      保存
                    </Button>
                    <Button
                      size="sm"
                      variant="outline"
                      onClick={cancelRename}
                    >
                      取消
                    </Button>
                  </>
                ) : (
                  <>
                    <span className="min-w-0 flex-1 truncate text-sm">
                      {tag.name}
                    </span>
                    <Button
                      size="sm"
                      variant="outline"
                      aria-label={`重命名 ${tag.name}`}
                      onClick={() => startRename(tag)}
                    >
                      重命名
                    </Button>
                    <Button
                      size="sm"
                      variant="destructive"
                      aria-label={`删除 ${tag.name}`}
                      onClick={() => {
                        setDeleteError(null)
                        setDeleting(tag)
                      }}
                    >
                      删除
                    </Button>
                  </>
                )}
              </li>
            ))}
          </ul>
        </QueryState>
        {renameError ? (
          <p role="alert" className="text-sm text-destructive">
            {renameError}
          </p>
        ) : null}

        <DialogFooter>
          <Button
            type="button"
            variant="outline"
            onClick={() => onOpenChange(false)}
          >
            关闭
          </Button>
        </DialogFooter>

        <DeleteConfirm
          open={deleting !== null}
          onOpenChange={(nextOpen) => {
            if (!nextOpen) {
              setDeleting(null)
              setDeleteError(null)
            }
          }}
          title="删除标签"
          description={
            deleting === null
              ? ''
              : `确认删除「${deleting.name}」？标签删除为软删除，会清理当前题目关联，历史版本中的标签快照仍会保留。`
          }
          pending={deleteMutation.isPending}
          error={deleteError}
          onConfirm={() => void confirmDelete()}
        />
      </DialogContent>
    </Dialog>
  )
}
