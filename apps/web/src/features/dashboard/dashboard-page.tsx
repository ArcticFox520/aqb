import { useQuery } from '@tanstack/react-query'
import {
  Activity,
  CheckCircle2,
  MonitorSmartphone,
  RefreshCw,
  Server,
} from 'lucide-react'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import { useAqbClient } from '@/lib/client-context'
import { isTauriRuntime } from '@/lib/client'

export function DashboardPage() {
  const client = useAqbClient()
  const healthQuery = useQuery({
    queryKey: ['health'],
    queryFn: () => client.getHealth(),
    refetchInterval: 30_000,
  })
  const infoQuery = useQuery({
    queryKey: ['info'],
    queryFn: () => client.getInfo(),
  })

  function refresh() {
    void healthQuery.refetch()
    void infoQuery.refetch()
  }

  return (
    <div className="mx-auto flex max-w-6xl flex-col gap-6">
      <header className="flex flex-col gap-3 sm:flex-row sm:items-end sm:justify-between">
        <div className="space-y-1">
          <p className="text-[11px] font-medium tracking-[0.22em] text-muted-foreground uppercase">
            Phase 2 · Data Foundation
          </p>
          <h1 className="text-3xl font-semibold tracking-tight text-balance">
            数据基础已就绪
          </h1>
          <p className="max-w-2xl text-sm leading-6 text-muted-foreground">
            SQLite Schema、迁移、文件与密钥存储、备份基础已接入。业务模块将按阶段实现，未完成模块在导航中明确标记。
          </p>
        </div>
        <Button variant="outline" size="sm" onClick={refresh}>
          <RefreshCw data-icon="inline-start" />
          刷新
        </Button>
      </header>

      <section className="grid gap-4 md:grid-cols-2 xl:grid-cols-4">
        <Card>
          <CardHeader>
            <CardDescription>运行状态</CardDescription>
            <CardTitle className="flex items-center gap-2">
              {healthQuery.isPending ? (
                <Skeleton className="h-5 w-20" />
              ) : healthQuery.isError ? (
                <Badge variant="destructive">不可用</Badge>
              ) : healthQuery.data.status === 'degraded' ? (
                <Badge variant="destructive">运行降级</Badge>
              ) : (
                <Badge>
                  <CheckCircle2 data-icon="inline-start" />
                  运行正常
                </Badge>
              )}
            </CardTitle>
          </CardHeader>
          <CardContent className="space-y-2 text-sm text-muted-foreground">
            {healthQuery.isError ? (
              <p>无法获取健康状态</p>
            ) : healthQuery.data?.status === 'degraded' ? (
              <p>存储检查失败，已进入降级模式</p>
            ) : (
              <p>HTTP 与桌面命令共用同一 Application</p>
            )}
            {healthQuery.data ? (
              <p>版本 {healthQuery.data.version}</p>
            ) : null}
          </CardContent>
        </Card>

        <Card>
          <CardHeader>
            <CardDescription>应用信息</CardDescription>
            <CardTitle>
              {infoQuery.isPending ? (
                <Skeleton className="h-5 w-28" />
              ) : infoQuery.isError ? (
                '应用信息不可用'
              ) : (
                infoQuery.data.name
              )}
            </CardTitle>
          </CardHeader>
          <CardContent className="space-y-2 text-sm text-muted-foreground">
            {infoQuery.data ? <p>版本 {infoQuery.data.version}</p> : null}
            <p>应用版本与 API 契约来自同一 workspace 包</p>
          </CardContent>
        </Card>

        <Card>
          <CardHeader>
            <CardDescription>当前入口</CardDescription>
            <CardTitle className="flex items-center gap-2">
              {isTauriRuntime() ? (
                <MonitorSmartphone className="size-4" />
              ) : (
                <Server className="size-4" />
              )}
              {isTauriRuntime() ? 'Tauri Desktop' : 'HTTP / Axum'}
            </CardTitle>
          </CardHeader>
          <CardContent className="space-y-2 text-sm text-muted-foreground">
            <p>
              {isTauriRuntime()
                ? '通过 Tauri Commands 调用 Rust，不启动 localhost HTTP'
                : '通过统一 API 客户端访问 /api/v1'}
            </p>
            <p>默认仅监听 127.0.0.1</p>
          </CardContent>
        </Card>

        <Card>
          <CardHeader>
            <CardDescription>工程边界</CardDescription>
            <CardTitle className="flex items-center gap-2">
              <Activity className="size-4" />
              下一步
            </CardTitle>
          </CardHeader>
          <CardContent className="space-y-2 text-sm text-muted-foreground">
            <p>Phase 3：题库核心（尚未开始）</p>
            <p>业务页面尚未实现，导航中明确标记</p>
            <p>旧项目数据不会被新实例自动打开</p>
          </CardContent>
        </Card>
      </section>

      <Card>
        <CardHeader>
          <CardTitle>当前完成范围</CardTitle>
          <CardDescription>
            Phase 2 建立数据基础，不把业务占位页面伪装为已实现。
          </CardDescription>
        </CardHeader>
        <CardContent className="grid gap-3 text-sm sm:grid-cols-2 lg:grid-cols-3">
          {[
            'SQLite WAL、外键与完整 Schema',
            '独立数据目录与 SQLx Migration',
            'Settings / Jobs / Backups Repository',
            '文件存储、SHA-256 与路径校验',
            'ChaCha20-Poly1305 主密钥加密',
            '服务器与 Tauri 各自独立数据库',
            'VACUUM INTO 备份与 manifest 记录',
          ].map((item) => (
            <div
              key={item}
              className="flex items-start gap-2 rounded-lg border bg-muted/30 p-3"
            >
              <CheckCircle2 className="mt-0.5 size-4 shrink-0 text-brand" />
              <span>{item}</span>
            </div>
          ))}
        </CardContent>
      </Card>
    </div>
  )
}
