import { useEffect } from 'react'
import { zodResolver } from '@hookform/resolvers/zod'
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
import { contentErrorMessage, useContentInvalidation } from '@/features/content/content-hooks'
import { useAqbClient } from '@/lib/client-context'
import type { CreateBank, QuestionBank, UpdateBank } from '@/lib/contracts/content'

const bankFormSchema = z.object({
  name: z.string().trim().min(1, '题库名称不能为空'),
  description: z.string(),
  sort_order: z.string().regex(/^-?\d+$/, '排序必须是整数'),
  status: z.enum(['active', 'archived']),
})

type BankFormValues = z.infer<typeof bankFormSchema>

const selectClassName =
  'h-8 w-full rounded-lg border border-input bg-transparent px-2.5 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30'

function defaultValues(bank: QuestionBank | null): BankFormValues {
  if (bank === null) {
    return {
      name: '',
      description: '',
      sort_order: '0',
      status: 'active',
    }
  }
  return {
    name: bank.name,
    description: bank.description ?? '',
    sort_order: String(bank.sort_order),
    status: bank.status,
  }
}

interface QuestionBankFormDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  bank: QuestionBank | null
}

export function QuestionBankFormDialog({
  open,
  onOpenChange,
  bank,
}: QuestionBankFormDialogProps) {
  const client = useAqbClient()
  const invalidate = useContentInvalidation()
  const {
    register,
    handleSubmit,
    reset,
    setError,
    clearErrors,
    formState: { errors, isSubmitting },
  } = useForm<BankFormValues>({
    resolver: zodResolver(bankFormSchema),
    defaultValues: defaultValues(bank),
  })

  const createMutation = useMutation({
    mutationFn: (request: CreateBank) => client.questionBanks.create(request),
  })
  const updateMutation = useMutation({
    mutationFn: ({ id, request }: { id: string; request: UpdateBank }) =>
      client.questionBanks.update(id, request),
  })

  useEffect(() => {
    if (open) {
      reset(defaultValues(bank))
    }
  }, [bank, open, reset])

  const pending =
    isSubmitting || createMutation.isPending || updateMutation.isPending

  const submit = handleSubmit(async (values) => {
    clearErrors('root.server')
    const description =
      values.description.trim() === '' ? null : values.description.trim()
    const sortOrder = Number(values.sort_order)
    try {
      if (bank === null) {
        await createMutation.mutateAsync({
          name: values.name.trim(),
          description,
          sort_order: sortOrder,
        })
        toast.success('题库已创建')
      } else {
        await updateMutation.mutateAsync({
          id: bank.id,
          request: {
            expected_revision: bank.revision,
            name: values.name.trim(),
            description,
            sort_order: sortOrder,
            status: values.status,
          },
        })
        toast.success('题库已更新')
      }
      await invalidate.banks()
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
          <DialogTitle>{bank === null ? '新建题库' : '编辑题库'}</DialogTitle>
          <DialogDescription>
            题库名称区分大小写；修改或删除时需要携带当前 revision。
          </DialogDescription>
        </DialogHeader>
        <form className="flex flex-col gap-3" onSubmit={submit}>
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="bank-name">名称</Label>
            <Input id="bank-name" {...register('name')} />
            {errors.name ? (
              <p className="text-xs text-destructive">{errors.name.message}</p>
            ) : null}
          </div>
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="bank-description">描述</Label>
            <Textarea id="bank-description" {...register('description')} />
            {errors.description ? (
              <p className="text-xs text-destructive">
                {errors.description.message}
              </p>
            ) : null}
          </div>
          <div className="grid gap-3 sm:grid-cols-2">
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="bank-sort-order">排序</Label>
              <Input
                id="bank-sort-order"
                type="number"
                {...register('sort_order')}
              />
              {errors.sort_order ? (
                <p className="text-xs text-destructive">
                  {errors.sort_order.message}
                </p>
              ) : null}
            </div>
            {bank === null ? null : (
              <div className="flex flex-col gap-1.5">
                <Label htmlFor="bank-status">状态</Label>
                <select
                  id="bank-status"
                  className={selectClassName}
                  {...register('status')}
                >
                  <option value="active">启用</option>
                  <option value="archived">归档</option>
                </select>
                {errors.status ? (
                  <p className="text-xs text-destructive">
                    {errors.status.message}
                  </p>
                ) : null}
              </div>
            )}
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
