import { useState } from 'react'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import { Label } from '@/components/ui/label'
import { QueryState } from '@/components/query-state'
import { contentErrorMessage } from '@/features/content/content-hooks'
import type { AiBindings, AiPurpose } from '@/lib/contracts/ai'
import { useBindings, useSetBindings } from './content-hooks'
import { AI_PURPOSE_LABELS } from './labels'

const PURPOSES: AiPurpose[] = [
  'knowledge_extraction',
  'question_generation',
]

const selectClassName =
  'h-8 w-full rounded-lg border border-input bg-transparent px-2.5 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 disabled:cursor-not-allowed disabled:opacity-50 dark:bg-input/30'

interface BindingsFormProps {
  bindings: AiBindings
  pending: boolean
  onSave: (bindings: Record<string, string | null>) => void
}

function BindingsForm({ bindings, pending, onSave }: BindingsFormProps) {
  const [values, setValues] = useState<Record<AiPurpose, string>>({
    knowledge_extraction: bindings.bindings.knowledge_extraction ?? '',
    question_generation: bindings.bindings.question_generation ?? '',
  })

  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(event) => {
        event.preventDefault()
        const payload: Record<string, string | null> = {}
        for (const purpose of PURPOSES) {
          const value = values[purpose]
          payload[purpose] = value === '' ? null : value
        }
        onSave(payload)
      }}
    >
      <div className="grid gap-3 sm:grid-cols-2">
        {PURPOSES.map((purpose) => (
          <div key={purpose} className="flex flex-col gap-1.5">
            <Label htmlFor={`binding-${purpose}`}>
              {AI_PURPOSE_LABELS[purpose]}
            </Label>
            <select
              id={`binding-${purpose}`}
              className={selectClassName}
              value={values[purpose]}
              onChange={(event) =>
                setValues((previous) => ({
                  ...previous,
                  [purpose]: event.target.value,
                }))
              }
            >
              <option value="">未绑定</option>
              {bindings.models.map((model) => (
                <option key={model.id} value={model.id}>
                  {model.display_name
                    ? `${model.display_name}（${model.model_name}）`
                    : model.model_name}
                </option>
              ))}
            </select>
          </div>
        ))}
      </div>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="text-xs text-muted-foreground">
          只列出已启用的模型；留空保存即解除绑定。
        </p>
        <Button type="submit" size="sm" disabled={pending}>
          {pending ? '保存中…' : '保存绑定'}
        </Button>
      </div>
    </form>
  )
}

export function BindingsSection() {
  const bindingsQuery = useBindings()
  const setBindingsMutation = useSetBindings()
  const [error, setError] = useState<string | null>(null)

  async function save(bindings: Record<string, string | null>) {
    setError(null)
    try {
      await setBindingsMutation.mutateAsync(bindings)
      toast.success('用途绑定已保存')
    } catch (caught) {
      const message = contentErrorMessage(caught)
      setError(message)
      toast.error(message)
    }
  }

  const data = bindingsQuery.data
  const bindingKey = data
    ? `${data.bindings.knowledge_extraction ?? ''}:${data.bindings.question_generation ?? ''}`
    : ''

  return (
    <section aria-label="用途绑定" className="flex flex-col gap-3">
      <div className="space-y-1">
        <h2 className="text-xl font-semibold tracking-tight">用途绑定</h2>
        <p className="text-sm text-muted-foreground">
          为知识点提取与题目生成指定默认模型；生成任务也可显式覆盖模型。
        </p>
      </div>
      <QueryState
        isLoading={bindingsQuery.isPending}
        isError={bindingsQuery.isError}
        error={bindingsQuery.error}
        onRetry={() => void bindingsQuery.refetch()}
      >
        {data ? (
          <div className="flex flex-col gap-3 rounded-xl border bg-card p-4">
            <BindingsForm
              key={bindingKey}
              bindings={data}
              pending={setBindingsMutation.isPending}
              onSave={(next) => void save(next)}
            />
            {error ? (
              <p role="alert" className="text-sm text-destructive">
                {error}
              </p>
            ) : null}
          </div>
        ) : null}
      </QueryState>
    </section>
  )
}
