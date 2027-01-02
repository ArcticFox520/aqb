import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Download, RefreshCw, Trash2, Upload } from 'lucide-react'
import { useState } from 'react'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Skeleton } from '@/components/ui/skeleton'
import { AqbClientError } from '@/lib/api-contract'
import { useAqbClient } from '@/lib/client-context'
import { formatDateTime } from '@/features/learning/shared'
import type { BackupDownloadResult } from '@/lib/contracts/backups'

function backupErrorMessage(value: unknown): string {
  if (value instanceof AqbClientError && value.code === 50302) {
    return '维护模式中：恢复待重启或正在执行，写操作已暂停。'
  }
  if (value instanceof Error) {
    return value.message
  }
  return String(value)
}

function formatBytes(value: number | null): string {
  if (value === null) return '—'
  if (value < 1024) return `${value} B`
  if (value < 1024 * 1024) return `${(value / 1024).toFixed(1)} KiB`
  return `${(value / (1024 * 1024)).toFixed(1)} MiB`
}

function triggerDownload(result: BackupDownloadResult, onDone: (message: string) => void) {
  if (!result.content_base64) {
    onDone(`已保存到下载目录：${result.filename}`)
    return
  }
  if (typeof URL.createObjectURL !== 'function') {
    onDone(`下载已准备：${result.filename}`)
    return
  }
  const binary = atob(result.content_base64)
  const bytes = new Uint8Array(binary.length)
  for (let index = 0; index < binary.length; index += 1) {
    bytes[index] = binary.charCodeAt(index)
  }
  const blob = new Blob([bytes], { type: 'application/zip' })
  const url = URL.createObjectURL(blob)
  const link = document.createElement('a')
  link.href = url
  link.download = result.filename
  document.body.appendChild(link)
  link.click()
  link.remove()
  URL.revokeObjectURL(url)
  onDone(`已下载：${result.filename}`)
}

export function BackupsPage() {
  const client = useAqbClient()
  const queryClient = useQueryClient()
  const [note, setNote] = useState('')
  const [error, setError] = useState<string | null>(null)
  const [notice, setNotice] = useState<string | null>(null)
  const [confirmRestoreId, setConfirmRestoreId] = useState<string | null>(null)
  const [restartRequired, setRestartRequired] = useState(false)

  const backupsQuery = useQuery({
    queryKey: ['backups', 'list'],
    queryFn: () => client.backups.list({ page: 1, page_size: 100 }),
  })
  const statusQuery = useQuery({
    queryKey: ['backups', 'restore-status'],
    queryFn: () => client.backups.restoreStatus(),
  })

  function invalidate() {
    void queryClient.invalidateQueries({ queryKey: ['backups'] })
  }

  const createMutation = useMutation({
    mutationFn: () =>
      client.backups.create({ note: note.trim() === '' ? null : note.trim() }),
    onSuccess: (view) => {
      setError(null)
      setNotice(`已创建备份：${view.filename}`)
      setNote('')
      invalidate()
    },
    onError: (value) => setError(backupErrorMessage(value)),
  })
  const deleteMutation = useMutation({
    mutationFn: (id: string) => client.backups.delete(id),
    onSuccess: () => {
      setError(null)
      setNotice('备份已删除')
      invalidate()
    },
    onError: (value) => setError(backupErrorMessage(value)),
  })
  const restoreMutation = useMutation({
    mutationFn: (id: string) => client.backups.restore(id),
    onSuccess: (result) => {
      setError(null)
      setConfirmRestoreId(null)
      setRestartRequired(result.restart_required)
      setNotice(
        `恢复已准备：pre_restore=${result.pre_restore_backup_id ?? '—'}。请重启应用或服务器以完成替换。`,
      )
      invalidate()
    },
    onError: (value) => setError(backupErrorMessage(value)),
  })
  const downloadMutation = useMutation({
    mutationFn: (id: string) => client.backups.download(id),
    onSuccess: (result) => {
      setError(null)
      triggerDownload(result, setNotice)
    },
    onError: (value) => setError(backupErrorMessage(value)),
  })

  const status = statusQuery.data
  const needsRestart = restartRequired || status?.restart_required === true
  const warnings = Array.from(
    new Set([...(status?.warnings ?? []), ...(restoreMutation.data?.warnings ?? [])]),
  )

  return (
    <div className="mx-auto flex max-w-5xl flex-col gap-5">
      <header className="flex flex-wrap items-start justify-between gap-3">
        <div className="space-y-1">
          <p className="text-[11px] font-medium tracking-[0.22em] text-muted-foreground uppercase">
            System
          </p>
          <h1 className="text-3xl font-semibold tracking-tight">备份</h1>
          <p className="text-sm text-muted-foreground">
            本地一致快照、恢复与保留策略；恢复会先创建 pre_restore 备份，并在重启后完成替换。
          </p>
        </div>
        <Button variant="outline" size="sm" onClick={() => void backupsQuery.refetch()}>
          <RefreshCw data-icon="inline-start" />
          刷新
        </Button>
      </header>

      {(needsRestart || status?.phase !== 'none') && (
        <Card>
          <CardHeader>
            <CardTitle className="text-base">恢复状态</CardTitle>
            <CardDescription>
              阶段：{status?.phase ?? 'none'}
              {status?.backup_id ? ` · 备份 ${status.backup_id}` : ''}
              {status?.pre_restore_backup_id
                ? ` · pre_restore ${status.pre_restore_backup_id}`
                : ''}
            </CardDescription>
          </CardHeader>
          <CardContent className="space-y-2 text-sm">
            {needsRestart && (
              <p role="alert" className="rounded-md border border-amber-500/50 bg-amber-500/10 p-3 text-amber-700 dark:text-amber-400">
                恢复已准备，请重启应用/服务器以完成数据替换；重启前请停止继续写入。
              </p>
            )}
            {status?.phase === 'completed' && <p>恢复已完成。</p>}
            {status?.phase === 'rolled_back' && <p>恢复失败并已回滚，原数据已恢复。</p>}
            {warnings.includes('ai_keys_require_reentry') && (
              <p role="alert" className="text-destructive">
                检测到目标数据根缺少原主密钥：恢复后需要在 AI 服务商页面重新录入 API Key。
              </p>
            )}
            {status?.error && <p className="text-destructive">错误：{status.error}</p>}
          </CardContent>
        </Card>
      )}

      <Card>
        <CardHeader>
          <CardTitle className="text-base">创建备份</CardTitle>
          <CardDescription>
            默认包含上传、文档、页面、答案与配置；不包含主密钥、备份、日志和导出文件。
          </CardDescription>
        </CardHeader>
        <CardContent className="space-y-3">
          <div className="space-y-1">
            <Label htmlFor="backup-note">备份备注（可选）</Label>
            <Input
              id="backup-note"
              value={note}
              onChange={(event) => setNote(event.target.value)}
              placeholder="例如：升级前备份"
            />
          </div>
          {error && (
            <p role="alert" className="text-sm text-destructive">
              操作失败：{error}
            </p>
          )}
          {notice && <p className="text-sm text-muted-foreground">{notice}</p>}
          <Button
            disabled={createMutation.isPending}
            onClick={() => createMutation.mutate()}
          >
            <Upload data-icon="inline-start" />
            创建备份
          </Button>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle className="text-base">备份列表</CardTitle>
          <CardDescription>下载只返回归档文件；恢复或删除需在此确认。</CardDescription>
        </CardHeader>
        <CardContent>
          {backupsQuery.isPending ? (
            <Skeleton className="h-24 w-full" />
          ) : backupsQuery.isError ? (
            <p role="alert" className="text-sm text-destructive">
              无法加载备份：{backupErrorMessage(backupsQuery.error)}
            </p>
          ) : backupsQuery.data.items.length === 0 ? (
            <p className="text-sm text-muted-foreground">暂无备份。</p>
          ) : (
            <ul className="space-y-3">
              {backupsQuery.data.items.map((backup) => (
                <li key={backup.id} className="space-y-2 rounded-md border p-3">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div>
                      <p className="font-medium">{backup.filename}</p>
                      <p className="text-xs text-muted-foreground">
                        {backup.backup_type} · {formatBytes(backup.size_bytes)} ·{' '}
                        {formatDateTime(backup.created_at)}
                        {backup.note ? ` · ${backup.note}` : ''}
                      </p>
                    </div>
                    <div className="flex items-center gap-2">
                      <Badge variant={backup.status === 'failed' ? 'destructive' : 'outline'}>
                        {backup.status}
                      </Badge>
                    </div>
                  </div>
                  {backup.error_message && (
                    <p className="text-xs text-destructive">{backup.error_message}</p>
                  )}
                  <div className="flex flex-wrap gap-2">
                    <Button
                      size="sm"
                      variant="outline"
                      disabled={downloadMutation.isPending}
                      onClick={() => downloadMutation.mutate(backup.id)}
                    >
                      <Download data-icon="inline-start" />
                      下载
                    </Button>
                    <Button
                      size="sm"
                      variant="outline"
                      disabled={backup.status !== 'succeeded'}
                      onClick={() => setConfirmRestoreId(backup.id)}
                    >
                      恢复
                    </Button>
                    <Button
                      size="sm"
                      variant="outline"
                      disabled={deleteMutation.isPending || backup.status === 'running'}
                      onClick={() => deleteMutation.mutate(backup.id)}
                    >
                      <Trash2 data-icon="inline-start" />
                      删除
                    </Button>
                  </div>
                  {confirmRestoreId === backup.id && (
                    <div className="space-y-2 rounded-md border border-destructive/40 p-3 text-sm">
                      <p>
                        确认从该备份恢复？系统会先创建 pre_restore 备份，恢复在下一次启动时完成。
                      </p>
                      <div className="flex flex-wrap gap-2">
                        <Button
                          size="sm"
                          variant="destructive"
                          disabled={restoreMutation.isPending}
                          onClick={() => restoreMutation.mutate(backup.id)}
                        >
                          确认恢复
                        </Button>
                        <Button
                          size="sm"
                          variant="outline"
                          onClick={() => setConfirmRestoreId(null)}
                        >
                          取消
                        </Button>
                      </div>
                    </div>
                  )}
                </li>
              ))}
            </ul>
          )}
        </CardContent>
      </Card>
    </div>
  )
}
