import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useMemo, useState } from 'react'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { Checkbox } from '@/components/ui/checkbox'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Skeleton } from '@/components/ui/skeleton'
import { useAqbClient } from '@/lib/client-context'
import type {
  SettingChange,
  SettingEntry,
  SettingsView,
} from '@/lib/contracts/settings'

const settingsKeys = {
  view: ['settings', 'unified'] as const,
  audit: ['settings', 'audit'] as const,
}

type DraftValue = string | boolean
type Drafts = Record<string, DraftValue>

function draftFromEntry(entry: SettingEntry): DraftValue {
  if (typeof entry.value === 'boolean') {
    return entry.value
  }
  if (Array.isArray(entry.value)) {
    return entry.value.map(String).join(', ')
  }
  if (typeof entry.value === 'string' || typeof entry.value === 'number') {
    return String(entry.value)
  }
  return JSON.stringify(entry.value)
}

function valueFromDraft(entry: SettingEntry, draft: DraftValue): unknown {
  if (typeof entry.value === 'boolean') {
    return draft === true
  }
  if (typeof entry.value === 'number') {
    const parsed = Number(draft)
    return Number.isFinite(parsed) ? parsed : draft
  }
  if (Array.isArray(entry.value)) {
    return String(draft)
      .split(',')
      .map((part) => part.trim())
      .filter((part) => part !== '')
  }
  if (typeof entry.value === 'string') {
    return String(draft)
  }
  return draft
}

function messageOf(error: unknown): string {
  if (error instanceof Error) {
    return error.message
  }
  return String(error)
}

function formatTime(value: number): string {
  return value > 0 ? new Date(value).toLocaleString() : '—'
}

function buildDrafts(view: SettingsView): Drafts {
  const drafts: Drafts = {}
  for (const entry of view.entries) {
    drafts[entry.key] = draftFromEntry(entry)
  }
  return drafts
}

function SettingsEntriesForm({ view }: { view: SettingsView }) {
  const client = useAqbClient()
  const queryClient = useQueryClient()
  const [drafts, setDrafts] = useState<Drafts>(() => buildDrafts(view))
  const [error, setError] = useState<string | null>(null)
  const [saved, setSaved] = useState(false)

  const changed = useMemo(() => {
    const changes: SettingChange[] = []
    for (const entry of view.entries) {
      const draft = drafts[entry.key]
      if (draft === undefined) {
        continue
      }
      const value = valueFromDraft(entry, draft)
      if (JSON.stringify(value) !== JSON.stringify(entry.value)) {
        changes.push({
          key: entry.key,
          value,
          expected_version: entry.version,
        })
      }
    }
    return changes
  }, [drafts, view.entries])

  const mutation = useMutation({
    mutationFn: (changes: SettingChange[]) =>
      client.settings.updateBatch({ changes }),
    onSuccess: (nextView) => {
      queryClient.setQueryData(settingsKeys.view, nextView)
      setError(null)
      setSaved(true)
      void queryClient.invalidateQueries({
        queryKey: settingsKeys.audit,
      })
      void queryClient.invalidateQueries({ queryKey: ['learning'] })
    },
    onError: (value) => {
      setSaved(false)
      setError(messageOf(value))
    },
  })

  const auditQuery = useQuery({
    queryKey: [...settingsKeys.audit, 1],
    queryFn: () => client.settings.audit({ page: 1, page_size: 5 }),
  })

  const readOnly = view.read_only

  return (
    <div className="space-y-6">
      <div className="space-y-3">
        <h3 className="text-sm font-medium">只读运行状态</h3>
        <dl className="grid gap-3 text-sm sm:grid-cols-2 lg:grid-cols-3">
          <div>
            <dt className="text-muted-foreground">入口模式</dt>
            <dd>{readOnly.entry_mode}</dd>
          </div>
          <div>
            <dt className="text-muted-foreground">安全模式</dt>
            <dd>{readOnly.security_mode}</dd>
          </div>
          <div>
            <dt className="text-muted-foreground">Schema 版本</dt>
            <dd>{readOnly.schema_version}</dd>
          </div>
          <div>
            <dt className="text-muted-foreground">SM-2 参数</dt>
            <dd>
              初始 {readOnly.sm2_policy.initial_interval_days} 天 / ease{' '}
              {readOnly.sm2_policy.ease_default} / 最低{' '}
              {readOnly.sm2_policy.min_ease} / 掌握{' '}
              {readOnly.sm2_policy.mastered_interval_days} 天
            </dd>
          </div>
          <div>
            <dt className="text-muted-foreground">统计缓存</dt>
            <dd>
              版本 {readOnly.stats_state.caliber_version}，时区{' '}
              {readOnly.stats_state.timezone}，主观题阈值{' '}
              {readOnly.stats_state.subjective_correct_ratio}
            </dd>
          </div>
          <div>
            <dt className="text-muted-foreground">缓存重建时间</dt>
            <dd>{formatTime(readOnly.stats_state.rebuilt_at)}</dd>
          </div>
        </dl>
      </div>

      <div className="space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h3 className="text-sm font-medium">可编辑设置</h3>
            <p className="text-xs text-muted-foreground">
              保存时会携带版本号做乐观并发校验，并写入设置审计。
            </p>
          </div>
          <Button
            disabled={mutation.isPending || changed.length === 0}
            onClick={() => {
              setSaved(false)
              setError(null)
              mutation.mutate(changed)
            }}
          >
            保存设置
          </Button>
        </div>

        {view.entries.map((entry) => {
          const inputId = `setting-${entry.key.replace(/[^a-zA-Z0-9]+/g, '-')}`
          const draft = drafts[entry.key]
          const isBoolean = typeof entry.value === 'boolean'
          return (
            <div
              key={entry.key}
              className="grid gap-2 rounded-md border p-3 sm:grid-cols-[minmax(0,1fr)_minmax(0,1fr)] sm:items-center"
            >
              <div className="space-y-1">
                <Label htmlFor={inputId} className="font-mono text-xs">
                  {entry.key}
                </Label>
                <p className="text-xs text-muted-foreground">
                  {entry.description ?? entry.category}
                </p>
                <span className="text-[11px] text-muted-foreground">
                  版本 {entry.version}
                  {entry.updated_at > 0
                    ? ` · 更新于 ${formatTime(entry.updated_at)}`
                    : ' · 默认值'}
                </span>
              </div>
              {isBoolean ? (
                <label className="flex items-center gap-2 text-sm">
                  <Checkbox
                    id={inputId}
                    checked={draft === true}
                    onCheckedChange={(value) => {
                      setSaved(false)
                      setDrafts((current) => ({
                        ...current,
                        [entry.key]: value === true,
                      }))
                    }}
                  />
                  {draft === true ? '启用' : '关闭'}
                </label>
              ) : (
                <Input
                  id={inputId}
                  type={typeof entry.value === 'number' ? 'number' : 'text'}
                  step={entry.key === 'stats.subjective_correct_ratio' ? '0.05' : undefined}
                  value={typeof draft === 'string' ? draft : ''}
                  onChange={(event) => {
                    setSaved(false)
                    setDrafts((current) => ({
                      ...current,
                      [entry.key]: event.target.value,
                    }))
                  }}
                  placeholder={
                    Array.isArray(entry.value)
                      ? '用逗号分隔，例如 single_choice, short_answer'
                      : undefined
                  }
                />
              )}
            </div>
          )
        })}

        {error && (
          <p role="alert" className="text-sm text-destructive">
            保存设置失败：{error}
          </p>
        )}
        {saved && (
          <p role="status" className="text-sm text-muted-foreground">
            设置已保存并写入审计。
          </p>
        )}
      </div>

      <div className="space-y-2">
        <h3 className="text-sm font-medium">最近设置审计</h3>
        {auditQuery.isPending ? (
          <Skeleton className="h-16 w-full" />
        ) : auditQuery.isError ? (
          <p role="alert" className="text-sm text-destructive">
            无法加载设置审计：{messageOf(auditQuery.error)}
          </p>
        ) : auditQuery.data.items.length === 0 ? (
          <p className="text-sm text-muted-foreground">暂无设置变更记录。</p>
        ) : (
          <ul className="divide-y rounded-md border text-xs">
            {auditQuery.data.items.map((item) => (
              <li key={item.id} className="flex flex-wrap gap-2 p-2">
                <Badge variant="outline" className="font-mono">
                  {item.setting_key}
                </Badge>
                <span className="text-muted-foreground">
                  {JSON.stringify(item.old_value ?? null)} →{' '}
                  {JSON.stringify(item.new_value)}
                </span>
                <span className="text-muted-foreground">
                  {item.actor} · v{item.version} · {formatTime(item.created_at)}
                </span>
              </li>
            ))}
          </ul>
        )}
      </div>
    </div>
  )
}

export function UnifiedSettingsCard() {
  const client = useAqbClient()
  const query = useQuery({
    queryKey: settingsKeys.view,
    queryFn: () => client.settings.list(),
  })
  return (
    <Card>
      <CardHeader>
        <CardTitle>统一设置与审计</CardTitle>
        <CardDescription>
          学习、统计、备份、题目生成与 OCR 默认值的统一配置入口（只读状态 + 白名单编辑）。
        </CardDescription>
      </CardHeader>
      <CardContent>
        {query.isPending ? (
          <Skeleton className="h-48 w-full" />
        ) : query.isError ? (
          <div className="flex flex-wrap items-center gap-2">
            <p role="alert" className="text-sm text-destructive">
              无法加载设置：{messageOf(query.error)}
            </p>
            <Button
              size="sm"
              variant="outline"
              onClick={() => void query.refetch()}
            >
              重试
            </Button>
          </div>
        ) : (
          <SettingsEntriesForm view={query.data} />
        )}
      </CardContent>
    </Card>
  )
}
