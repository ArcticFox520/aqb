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
import { Textarea } from '@/components/ui/textarea'
import { contentErrorMessage } from '@/features/content/content-hooks'
import type {
  AiProvider,
  CreateProvider,
  UpdateProvider,
} from '@/lib/contracts/ai'
import { useCreateProvider, useUpdateProvider } from './content-hooks'

function serializeHeaders(headers: Record<string, string>): string {
  return Object.entries(headers)
    .map(([name, value]) => `${name}: ${value}`)
    .join('\n')
}

function parseHeaders(raw: string): Record<string, string> {
  const headers: Record<string, string> = {}
  for (const line of raw.split('\n')) {
    const trimmed = line.trim()
    if (trimmed === '') {
      continue
    }
    const separator = trimmed.indexOf(':')
    if (separator <= 0) {
      throw new Error('自定义 Header 格式应为 Name: Value')
    }
    const name = trimmed.slice(0, separator).trim()
    const value = trimmed.slice(separator + 1).trim()
    if (name === '') {
      throw new Error('自定义 Header 名称不能为空')
    }
    headers[name] = value
  }
  return headers
}

interface ProviderFormDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  provider?: AiProvider | null
}

export function ProviderFormDialog({
  open,
  onOpenChange,
  provider = null,
}: ProviderFormDialogProps) {
  const createMutation = useCreateProvider()
  const updateMutation = useUpdateProvider()
  const editing = provider !== null
  const [name, setName] = useState(provider?.name ?? '')
  const [baseUrl, setBaseUrl] = useState(provider?.base_url ?? '')
  const [apiKey, setApiKey] = useState('')
  const [clearApiKey, setClearApiKey] = useState(false)
  const [timeoutSeconds, setTimeoutSeconds] = useState(
    String(provider?.timeout_seconds ?? 60),
  )
  const [maxRetries, setMaxRetries] = useState(
    String(provider?.max_retries ?? 2),
  )
  const [headersText, setHeadersText] = useState(() =>
    serializeHeaders(provider?.custom_headers ?? {}),
  )
  const [enabled, setEnabled] = useState(provider?.enabled ?? true)
  const [error, setError] = useState<string | null>(null)

  const pending = createMutation.isPending || updateMutation.isPending

  async function submit() {
    setError(null)
    const trimmedName = name.trim()
    const trimmedBaseUrl = baseUrl.trim()
    if (trimmedName === '') {
      setError('请输入 Provider 名称')
      return
    }
    if (trimmedBaseUrl === '') {
      setError('请输入 Base URL')
      return
    }
    const timeout = Number(timeoutSeconds)
    if (!Number.isFinite(timeout) || timeout <= 0) {
      setError('超时时间必须大于 0')
      return
    }
    const retries = Number(maxRetries)
    if (!Number.isInteger(retries) || retries < 0) {
      setError('最大重试次数必须是非负整数')
      return
    }
    let customHeaders: Record<string, string>
    try {
      customHeaders = parseHeaders(headersText)
    } catch (caught) {
      setError(contentErrorMessage(caught))
      return
    }
    const trimmedKey = apiKey.trim()
    try {
      if (!editing) {
        const request: CreateProvider = {
          name: trimmedName,
          base_url: trimmedBaseUrl,
          timeout_seconds: timeout,
          max_retries: retries,
          custom_headers: customHeaders,
          enabled,
        }
        if (trimmedKey !== '') {
          request.api_key = trimmedKey
        }
        await createMutation.mutateAsync(request)
        toast.success('Provider 已创建')
      } else {
        const request: UpdateProvider = {
          name: trimmedName,
          base_url: trimmedBaseUrl,
          clear_api_key: clearApiKey,
          timeout_seconds: timeout,
          max_retries: retries,
          custom_headers: customHeaders,
          enabled,
        }
        if (!clearApiKey && trimmedKey !== '') {
          request.api_key = trimmedKey
        }
        await updateMutation.mutateAsync({
          id: provider.id,
          request,
        })
        toast.success('Provider 已保存')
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
          <DialogTitle>{editing ? '编辑 Provider' : '新建 Provider'}</DialogTitle>
          <DialogDescription>
            API Key 仅以密码字段提交，不会回显或写入浏览器存储。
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
            <Label htmlFor="provider-name">名称</Label>
            <Input
              id="provider-name"
              value={name}
              onChange={(event) => setName(event.target.value)}
            />
          </div>
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="provider-base-url">Base URL</Label>
            <Input
              id="provider-base-url"
              placeholder="http://127.0.0.1:1234/v1"
              value={baseUrl}
              onChange={(event) => setBaseUrl(event.target.value)}
            />
          </div>
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="provider-api-key">API Key</Label>
            <Input
              id="provider-api-key"
              type="password"
              autoComplete="new-password"
              placeholder={
                editing ? '留空保留当前 API Key' : '输入 API Key（可选）'
              }
              disabled={clearApiKey}
              value={apiKey}
              onChange={(event) => setApiKey(event.target.value)}
            />
            <p className="text-xs text-muted-foreground">
              {editing
                ? provider.has_api_key
                  ? `当前已配置 API Key（末 4 位 ${provider.api_key_hint ?? '****'}）`
                  : '当前未配置 API Key'
                : '创建后可继续编辑，Key 不会回显。'}
            </p>
          </div>
          {editing && provider.has_api_key ? (
            <label className="flex items-center gap-2 text-sm">
              <Checkbox
                id="provider-clear-api-key"
                aria-label="清除现有 API Key"
                checked={clearApiKey}
                onCheckedChange={(checked) => {
                  setClearApiKey(Boolean(checked))
                  if (checked) {
                    setApiKey('')
                  }
                }}
              />
              清除现有 API Key
            </label>
          ) : null}
          <div className="grid gap-3 sm:grid-cols-2">
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="provider-timeout">超时（秒）</Label>
              <Input
                id="provider-timeout"
                type="number"
                min={0}
                step="1"
                value={timeoutSeconds}
                onChange={(event) => setTimeoutSeconds(event.target.value)}
              />
            </div>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="provider-max-retries">最大重试</Label>
              <Input
                id="provider-max-retries"
                type="number"
                min={0}
                step="1"
                value={maxRetries}
                onChange={(event) => setMaxRetries(event.target.value)}
              />
            </div>
          </div>
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="provider-headers">
              自定义 Headers（每行 Name: Value）
            </Label>
            <Textarea
              id="provider-headers"
              rows={2}
              placeholder="X-Custom-Header: value"
              value={headersText}
              onChange={(event) => setHeadersText(event.target.value)}
            />
          </div>
          <label className="flex items-center gap-2 text-sm">
            <Checkbox
              id="provider-enabled"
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
