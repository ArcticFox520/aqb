import { useState } from 'react'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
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
import { contentErrorMessage } from '@/features/content/content-hooks'
import type {
  AiCapability,
  AiCapabilityKind,
  AiModel,
  AiProvider,
  CreateModel,
  UpdateModel,
} from '@/lib/contracts/ai'
import { useCreateModel, useUpdateModel } from './content-hooks'
import { AI_CAPABILITY_KIND_LABELS } from './labels'

const CAPABILITY_KINDS: AiCapabilityKind[] = [
  'structured_output',
  'json_mode',
  'vision',
]

type CapabilityState = Record<AiCapabilityKind, boolean | null>

function initialCapabilities(model: AiModel | null): CapabilityState {
  return {
    structured_output:
      model?.capabilities.structured_output?.supported ?? null,
    json_mode: model?.capabilities.json_mode?.supported ?? null,
    vision: model?.capabilities.vision?.supported ?? null,
  }
}

function buildCapabilities(
  state: CapabilityState,
): Partial<Record<AiCapabilityKind, AiCapability>> {
  const capabilities: Partial<Record<AiCapabilityKind, AiCapability>> = {}
  for (const kind of CAPABILITY_KINDS) {
    const supported = state[kind]
    if (supported !== null) {
      capabilities[kind] = {
        supported,
        source: 'manual',
        checked_at: null,
        note: null,
      }
    }
  }
  return capabilities
}

function parseOptionalInteger(raw: string, label: string): number | null {
  const trimmed = raw.trim()
  if (trimmed === '') {
    return null
  }
  const value = Number(trimmed)
  if (!Number.isInteger(value) || value <= 0) {
    throw new Error(`${label}必须是大于 0 的整数`)
  }
  return value
}

function parseOptionalTemperature(raw: string): number | null {
  const trimmed = raw.trim()
  if (trimmed === '') {
    return null
  }
  const value = Number(trimmed)
  if (!Number.isFinite(value) || value < 0 || value > 2) {
    throw new Error('默认温度必须在 0 到 2 之间')
  }
  return value
}

function capabilitySelectValue(value: boolean | null): string {
  if (value === null) {
    return ''
  }
  return value ? 'true' : 'false'
}

interface ModelFormDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  model?: AiModel | null
  providers: AiProvider[]
}

export function ModelFormDialog({
  open,
  onOpenChange,
  model = null,
  providers,
}: ModelFormDialogProps) {
  const createMutation = useCreateModel()
  const updateMutation = useUpdateModel()
  const editing = model !== null
  const initial = initialCapabilities(model)
  const [providerId, setProviderId] = useState(
    model?.provider_id ?? providers[0]?.id ?? '',
  )
  const [modelName, setModelName] = useState(model?.model_name ?? '')
  const [displayName, setDisplayName] = useState(model?.display_name ?? '')
  const [contextWindow, setContextWindow] = useState(
    model?.context_window === null || model?.context_window === undefined
      ? ''
      : String(model.context_window),
  )
  const [maxOutputTokens, setMaxOutputTokens] = useState(
    model?.max_output_tokens === null ||
      model?.max_output_tokens === undefined
      ? ''
      : String(model.max_output_tokens),
  )
  const [temperature, setTemperature] = useState(
    model?.default_temperature === null ||
      model?.default_temperature === undefined
      ? ''
      : String(model.default_temperature),
  )
  const [capabilities, setCapabilities] =
    useState<CapabilityState>(initial)
  const [enabled, setEnabled] = useState(model?.enabled ?? true)
  const [error, setError] = useState<string | null>(null)

  const pending = createMutation.isPending || updateMutation.isPending

  async function submit() {
    setError(null)
    const trimmedModelName = modelName.trim()
    if (providerId === '') {
      setError('请选择 Provider')
      return
    }
    if (trimmedModelName === '') {
      setError('请输入模型名称')
      return
    }
    let contextWindowValue: number | null
    let maxOutputValue: number | null
    let temperatureValue: number | null
    try {
      contextWindowValue = parseOptionalInteger(contextWindow, '上下文窗口')
      maxOutputValue = parseOptionalInteger(maxOutputTokens, '最大输出')
      temperatureValue = parseOptionalTemperature(temperature)
    } catch (caught) {
      setError(contentErrorMessage(caught))
      return
    }
    const capabilitiesChanged = CAPABILITY_KINDS.some(
      (kind) => capabilities[kind] !== initial[kind],
    )
    const trimmedDisplayName = displayName.trim()
    try {
      if (!editing) {
        const request: CreateModel = {
          provider_id: providerId,
          model_name: trimmedModelName,
          display_name:
            trimmedDisplayName === '' ? null : trimmedDisplayName,
          context_window: contextWindowValue,
          max_output_tokens: maxOutputValue,
          default_temperature: temperatureValue,
          capabilities: buildCapabilities(capabilities),
          enabled,
        }
        await createMutation.mutateAsync(request)
        toast.success('模型已创建')
      } else {
        const request: UpdateModel = {
          model_name: trimmedModelName,
          display_name:
            trimmedDisplayName === '' ? null : trimmedDisplayName,
          context_window: contextWindowValue,
          max_output_tokens: maxOutputValue,
          default_temperature: temperatureValue,
          enabled,
        }
        if (capabilitiesChanged) {
          request.capabilities = buildCapabilities(capabilities)
        }
        await updateMutation.mutateAsync({
          id: model.id,
          request,
        })
        toast.success('模型已保存')
      }
      onOpenChange(false)
    } catch (caught) {
      const message = contentErrorMessage(caught)
      setError(message)
      toast.error(message)
    }
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>{editing ? '编辑模型' : '新建模型'}</DialogTitle>
          <DialogDescription>
            配置模型参数与能力；探测结果和手工修改会在模型列表中标记来源。
          </DialogDescription>
        </DialogHeader>

        <form
          className="flex flex-col gap-3"
          onSubmit={(event) => {
            event.preventDefault()
            void submit()
          }}
        >
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="model-provider">Provider</Label>
            <select
              id="model-provider"
              disabled={editing}
              className="h-8 w-full rounded-lg border border-input bg-transparent px-2.5 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 disabled:cursor-not-allowed disabled:opacity-50 dark:bg-input/30"
              value={providerId}
              onChange={(event) => setProviderId(event.target.value)}
            >
              {providers.length === 0 ? (
                <option value="">请先创建 Provider</option>
              ) : null}
              {providers.map((provider) => (
                <option key={provider.id} value={provider.id}>
                  {provider.name}
                </option>
              ))}
              {editing &&
              !providers.some(
                (provider) => provider.id === model.provider_id,
              ) ? (
                <option value={model.provider_id}>
                  {model.provider_id}
                </option>
              ) : null}
            </select>
          </div>
          <div className="grid gap-3 sm:grid-cols-2">
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="model-name">模型名称</Label>
              <Input
                id="model-name"
                value={modelName}
                onChange={(event) => setModelName(event.target.value)}
              />
            </div>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="model-display-name">显示名称</Label>
              <Input
                id="model-display-name"
                value={displayName}
                onChange={(event) => setDisplayName(event.target.value)}
              />
            </div>
          </div>
          <div className="grid gap-3 sm:grid-cols-3">
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="model-context-window">上下文窗口</Label>
              <Input
                id="model-context-window"
                type="number"
                min={1}
                step="1"
                value={contextWindow}
                onChange={(event) => setContextWindow(event.target.value)}
              />
            </div>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="model-max-output">最大输出</Label>
              <Input
                id="model-max-output"
                type="number"
                min={1}
                step="1"
                value={maxOutputTokens}
                onChange={(event) => setMaxOutputTokens(event.target.value)}
              />
            </div>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="model-temperature">默认温度</Label>
              <Input
                id="model-temperature"
                type="number"
                min={0}
                max={2}
                step="0.1"
                value={temperature}
                onChange={(event) => setTemperature(event.target.value)}
              />
            </div>
          </div>
          <div className="grid gap-3 sm:grid-cols-3">
            {CAPABILITY_KINDS.map((kind) => (
              <div key={kind} className="flex flex-col gap-1.5">
                <Label htmlFor={`model-capability-${kind}`}>
                  {AI_CAPABILITY_KIND_LABELS[kind]}
                </Label>
                <select
                  id={`model-capability-${kind}`}
                  className="h-8 w-full rounded-lg border border-input bg-transparent px-2.5 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30"
                  value={capabilitySelectValue(capabilities[kind])}
                  onChange={(event) => {
                    const value = event.target.value
                    setCapabilities((previous) => ({
                      ...previous,
                      [kind]:
                        value === ''
                          ? null
                          : value === 'true',
                    }))
                  }}
                >
                  <option value="">未知</option>
                  <option value="true">支持</option>
                  <option value="false">不支持</option>
                </select>
              </div>
            ))}
          </div>
          <label className="flex items-center gap-2 text-sm">
            <Checkbox
              id="model-enabled"
              aria-label="启用"
              checked={enabled}
              onCheckedChange={(checked) => setEnabled(Boolean(checked))}
            />
            启用
          </label>
          {error ? (
            <p role="alert" className="text-sm text-destructive">
              {error}
            </p>
          ) : null}
          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              disabled={pending}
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
