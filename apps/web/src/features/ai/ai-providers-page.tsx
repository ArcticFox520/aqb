import { useState } from 'react'
import { Plus } from 'lucide-react'
import { toast } from 'sonner'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { QueryState } from '@/components/query-state'
import { contentErrorMessage } from '@/features/content/content-hooks'
import type {
  AiCapabilityKind,
  AiModel,
  AiProbeResult,
  AiProvider,
} from '@/lib/contracts/ai'
import { BindingsSection } from './bindings-section'
import {
  useDeleteModel,
  useDeleteProvider,
  useModels,
  useProviders,
  useTestProvider,
} from './content-hooks'
import {
  AI_CAPABILITY_KIND_LABELS,
  AI_CAPABILITY_SOURCE_LABELS,
  AI_PROBE_CHECK_LABELS,
  AI_PROBE_STATUS_LABELS,
  AI_TEST_STATUS_LABELS,
} from './labels'
import { ModelFormDialog } from './model-form-dialog'
import { ProviderFormDialog } from './provider-form-dialog'
import { UsageSection } from './usage-section'

const CAPABILITY_KINDS: AiCapabilityKind[] = [
  'structured_output',
  'json_mode',
  'vision',
]

type DeleteTarget =
  | { kind: 'provider'; id: string; name: string }
  | { kind: 'model'; id: string; name: string }

function capabilitySummary(model: AiModel): string {
  const parts: string[] = []
  for (const kind of CAPABILITY_KINDS) {
    const capability = model.capabilities[kind]
    if (!capability) {
      continue
    }
    const supported =
      capability.supported === null
        ? '未知'
        : capability.supported
          ? '支持'
          : '不支持'
    parts.push(
      `${AI_CAPABILITY_KIND_LABELS[kind]}：${supported}（${AI_CAPABILITY_SOURCE_LABELS[capability.source]}）`,
    )
  }
  return parts.length > 0 ? parts.join('；') : '—'
}

function probeCheckText(
  check: AiProbeResult['checks'][number],
): string {
  const parts = [check.ok ? '通过' : '失败']
  if (check.check !== 'connectivity') {
    if (check.supported === true) {
      parts.push('支持')
    } else if (check.supported === false) {
      parts.push('不支持')
    } else {
      parts.push('未知')
    }
  }
  if (check.error) {
    parts.push(check.error)
  }
  return parts.join(' · ')
}

export function AiProvidersPage() {
  const providersQuery = useProviders()
  const modelsQuery = useModels()
  const providers = providersQuery.data ?? []
  const models = modelsQuery.data ?? []
  const deleteProviderMutation = useDeleteProvider()
  const deleteModelMutation = useDeleteModel()
  const testProviderMutation = useTestProvider()

  const [providerDialog, setProviderDialog] = useState<{
    provider: AiProvider | null
  } | null>(null)
  const [modelDialog, setModelDialog] = useState<{
    model: AiModel | null
  } | null>(null)
  const [probeResult, setProbeResult] = useState<{
    providerName: string
    result: AiProbeResult
  } | null>(null)
  const [probeError, setProbeError] = useState<string | null>(null)
  const [deleting, setDeleting] = useState<DeleteTarget | null>(null)
  const [deleteForce, setDeleteForce] = useState(false)
  const [deleteError, setDeleteError] = useState<string | null>(null)

  const deletePending =
    deleteProviderMutation.isPending || deleteModelMutation.isPending

  function openDelete(target: DeleteTarget) {
    setDeleteForce(false)
    setDeleteError(null)
    setDeleting(target)
  }

  async function confirmDelete() {
    if (deleting === null) {
      return
    }
    setDeleteError(null)
    try {
      if (deleting.kind === 'provider') {
        await deleteProviderMutation.mutateAsync({
          id: deleting.id,
          force: deleteForce,
        })
        toast.success('Provider 已删除')
      } else {
        await deleteModelMutation.mutateAsync({
          id: deleting.id,
          force: deleteForce,
        })
        toast.success('模型已删除')
      }
      setDeleting(null)
      setDeleteForce(false)
    } catch (caught) {
      const message = contentErrorMessage(caught)
      setDeleteError(message)
      toast.error(message)
    }
  }

  async function runProbe(provider: AiProvider) {
    setProbeError(null)
    try {
      const result = await testProviderMutation.mutateAsync({
        id: provider.id,
        request: {},
      })
      setProbeResult({ providerName: provider.name, result })
      toast.success('探测完成')
    } catch (caught) {
      const message = contentErrorMessage(caught)
      setProbeError(message)
      toast.error(message)
    }
  }

  function providerName(providerId: string): string {
    return (
      providers.find((provider) => provider.id === providerId)?.name ??
      providerId
    )
  }

  return (
    <div className="mx-auto flex max-w-6xl flex-col gap-6">
      <header className="flex flex-col gap-3 sm:flex-row sm:items-end sm:justify-between">
        <div className="space-y-1">
          <p className="text-[11px] font-medium tracking-[0.22em] text-muted-foreground uppercase">
            Phase 4 · AI Providers
          </p>
          <h1 className="text-3xl font-semibold tracking-tight">AI 服务商</h1>
          <p className="max-w-2xl text-sm leading-6 text-muted-foreground">
            管理 OpenAI-compatible Provider、模型、用途绑定与请求用量。API Key
            只以密码字段提交，页面只显示是否已配置和末 4 位提示。
          </p>
        </div>
        <Button onClick={() => setProviderDialog({ provider: null })}>
          <Plus data-icon="inline-start" />
          新建 Provider
        </Button>
      </header>

      <section aria-label="Provider 列表" className="flex flex-col gap-3">
        <div className="space-y-1">
          <h2 className="text-xl font-semibold tracking-tight">Provider</h2>
          <p className="text-sm text-muted-foreground">
            配置 Base URL、密钥、超时、重试与自定义 Header。
          </p>
        </div>
        <QueryState
          isLoading={providersQuery.isPending}
          isError={providersQuery.isError}
          error={providersQuery.error}
          isEmpty={
            !providersQuery.isPending &&
            !providersQuery.isError &&
            providers.length === 0
          }
          emptyTitle="暂无 Provider"
          emptyDescription="创建第一个 OpenAI-compatible Provider 后才能进行 AI 探测与生成。"
          onRetry={() => void providersQuery.refetch()}
        >
          <div className="overflow-hidden rounded-xl border">
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>名称</TableHead>
                  <TableHead>Base URL</TableHead>
                  <TableHead>API Key</TableHead>
                  <TableHead>状态</TableHead>
                  <TableHead>最近测试</TableHead>
                  <TableHead className="text-right">操作</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {providers.map((provider) => (
                  <TableRow key={provider.id}>
                    <TableCell className="font-medium">
                      {provider.name}
                    </TableCell>
                    <TableCell className="max-w-xs truncate font-mono text-xs">
                      {provider.base_url}
                    </TableCell>
                    <TableCell>
                      {provider.has_api_key ? (
                        <Badge variant="secondary">
                          已配置
                          {provider.api_key_hint
                            ? ` · 末 4 位 ${provider.api_key_hint}`
                            : ''}
                        </Badge>
                      ) : (
                        <Badge variant="outline">未配置</Badge>
                      )}
                    </TableCell>
                    <TableCell>
                      <Badge
                        variant={provider.enabled ? 'default' : 'outline'}
                      >
                        {provider.enabled ? '启用' : '禁用'}
                      </Badge>
                    </TableCell>
                    <TableCell>
                      {provider.last_test_status ? (
                        <Badge
                          variant={
                            provider.last_test_status === 'ok'
                              ? 'default'
                              : 'destructive'
                          }
                        >
                          {AI_TEST_STATUS_LABELS[provider.last_test_status]}
                        </Badge>
                      ) : (
                        <span className="text-sm text-muted-foreground">
                          未测试
                        </span>
                      )}
                      {provider.last_test_message ? (
                        <p
                          className="max-w-xs truncate text-xs text-muted-foreground"
                          title={provider.last_test_message}
                        >
                          {provider.last_test_message}
                        </p>
                      ) : null}
                    </TableCell>
                    <TableCell>
                      <div className="flex justify-end gap-1">
                        <Button
                          size="sm"
                          variant="outline"
                          aria-label={`探测 ${provider.name}`}
                          disabled={testProviderMutation.isPending}
                          onClick={() => void runProbe(provider)}
                        >
                          探测
                        </Button>
                        <Button
                          size="sm"
                          variant="outline"
                          aria-label={`编辑 ${provider.name}`}
                          onClick={() =>
                            setProviderDialog({ provider })
                          }
                        >
                          编辑
                        </Button>
                        <Button
                          size="sm"
                          variant="destructive"
                          aria-label={`删除 ${provider.name}`}
                          onClick={() =>
                            openDelete({
                              kind: 'provider',
                              id: provider.id,
                              name: provider.name,
                            })
                          }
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
        {probeError ? (
          <p role="alert" className="text-sm text-destructive">
            {probeError}
          </p>
        ) : null}
        {probeResult ? (
          <section
            aria-label="探测结果"
            className="rounded-xl border bg-card p-4"
          >
            <h3 className="font-medium">
              探测结果 · {probeResult.providerName}
            </h3>
            <ul className="mt-2 space-y-1 text-sm text-muted-foreground">
              {probeResult.result.checks.map((check) => (
                <li key={check.check}>
                  {AI_PROBE_CHECK_LABELS[check.check]}：
                  {probeCheckText(check)}
                </li>
              ))}
            </ul>
            {probeResult.result.model ? (
              <p className="mt-2 text-sm text-muted-foreground">
                模型：
                {probeResult.result.model.display_name ??
                  probeResult.result.model.model_name}
              </p>
            ) : null}
          </section>
        ) : null}
      </section>

      <section aria-label="模型列表" className="flex flex-col gap-3">
        <div className="flex flex-wrap items-end justify-between gap-2">
          <div className="space-y-1">
            <h2 className="text-xl font-semibold tracking-tight">模型</h2>
            <p className="text-sm text-muted-foreground">
              配置模型参数和结构化输出 / JSON 模式 / 视觉能力。
            </p>
          </div>
          <Button
            variant="outline"
            onClick={() => setModelDialog({ model: null })}
          >
            <Plus data-icon="inline-start" />
            新建模型
          </Button>
        </div>
        <QueryState
          isLoading={modelsQuery.isPending}
          isError={modelsQuery.isError}
          error={modelsQuery.error}
          isEmpty={
            !modelsQuery.isPending &&
            !modelsQuery.isError &&
            models.length === 0
          }
          emptyTitle="暂无模型"
          emptyDescription="为 Provider 添加模型后，才能绑定到知识点提取或题目生成用途。"
          onRetry={() => void modelsQuery.refetch()}
        >
          <div className="overflow-hidden rounded-xl border">
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>模型</TableHead>
                  <TableHead>Provider</TableHead>
                  <TableHead>参数</TableHead>
                  <TableHead>能力</TableHead>
                  <TableHead>状态</TableHead>
                  <TableHead>最近探测</TableHead>
                  <TableHead className="text-right">操作</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {models.map((model) => (
                  <TableRow key={model.id}>
                    <TableCell>
                      <p className="font-medium">{model.model_name}</p>
                      <p className="text-xs text-muted-foreground">
                        {model.display_name ?? '—'}
                      </p>
                    </TableCell>
                    <TableCell>{providerName(model.provider_id)}</TableCell>
                    <TableCell className="text-xs text-muted-foreground">
                      窗口 {model.context_window ?? '—'} · 输出{' '}
                      {model.max_output_tokens ?? '—'} · 温度{' '}
                      {model.default_temperature ?? '—'}
                    </TableCell>
                    <TableCell className="max-w-xs text-xs text-muted-foreground">
                      {capabilitySummary(model)}
                    </TableCell>
                    <TableCell>
                      <Badge variant={model.enabled ? 'default' : 'outline'}>
                        {model.enabled ? '启用' : '禁用'}
                      </Badge>
                    </TableCell>
                    <TableCell>
                      {model.last_probe_status
                        ? AI_PROBE_STATUS_LABELS[model.last_probe_status]
                        : '未探测'}
                    </TableCell>
                    <TableCell>
                      <div className="flex justify-end gap-1">
                        <Button
                          size="sm"
                          variant="outline"
                          aria-label={`编辑模型 ${model.model_name}`}
                          onClick={() => setModelDialog({ model })}
                        >
                          编辑
                        </Button>
                        <Button
                          size="sm"
                          variant="destructive"
                          aria-label={`删除模型 ${model.model_name}`}
                          onClick={() =>
                            openDelete({
                              kind: 'model',
                              id: model.id,
                              name: model.model_name,
                            })
                          }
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
      </section>

      <BindingsSection />

      <UsageSection providers={providers} models={models} />

      {providerDialog ? (
        <ProviderFormDialog
          key={providerDialog.provider?.id ?? 'create-provider'}
          open
          provider={providerDialog.provider}
          onOpenChange={(open) => {
            if (!open) {
              setProviderDialog(null)
            }
          }}
        />
      ) : null}
      {modelDialog ? (
        <ModelFormDialog
          key={modelDialog.model?.id ?? 'create-model'}
          open
          model={modelDialog.model}
          providers={providers}
          onOpenChange={(open) => {
            if (!open) {
              setModelDialog(null)
            }
          }}
        />
      ) : null}

      <AlertDialog
        open={deleting !== null}
        onOpenChange={(open) => {
          if (!open) {
            setDeleting(null)
            setDeleteForce(false)
            setDeleteError(null)
          }
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>
              {deleting?.kind === 'provider' ? '删除 Provider' : '删除模型'}
            </AlertDialogTitle>
            <AlertDialogDescription>
              {deleting
                ? `确认删除「${deleting.name}」？若仍被 AI 用途绑定，需要勾选强制解除绑定。`
                : ''}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <label className="flex items-center gap-2 text-sm">
            <Checkbox
              aria-label="强制解除绑定并删除"
              checked={deleteForce}
              onCheckedChange={(checked) =>
                setDeleteForce(Boolean(checked))
              }
            />
            强制解除用途绑定并删除
          </label>
          {deleteError ? (
            <p role="alert" className="text-sm text-destructive">
              {deleteError}
            </p>
          ) : null}
          <AlertDialogFooter>
            <AlertDialogCancel>取消</AlertDialogCancel>
            <AlertDialogAction
              disabled={deletePending}
              onClick={() => void confirmDelete()}
            >
              {deletePending ? '处理中…' : '删除'}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
