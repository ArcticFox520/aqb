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
import { learningKeys } from '@/features/learning/query-keys'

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
  const statsQuery = useQuery({
    queryKey: learningKeys.statistics.overview({}),
    queryFn: () => client.statistics.overview({}),
  })
  const reviewQuery = useQuery({
    queryKey: learningKeys.reviews.summary,
    queryFn: () => client.reviews.summary(),
  })
  const mistakesQuery = useQuery({
    queryKey: learningKeys.mistakes.list({ page: 1, page_size: 1 }),
    queryFn: () => client.mistakes.list({ page: 1, page_size: 1 }),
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
            Phase 7 · Local First
          </p>
          <h1 className="text-3xl font-semibold tracking-tight text-balance">
            学习与系统
          </h1>
          <p className="max-w-2xl text-sm leading-6 text-muted-foreground">
            题库、资料解析 / OCR、AI 生成与审核、练习/阅卷/复习/考试/统计、备份恢复与 LAN 安全均已接入；便携版默认离线可用。
          </p>
        </div>
        <Button variant="outline" size="sm" onClick={refresh}>
          <RefreshCw data-icon="inline-start" />
          刷新
        </Button>
      </header>

      <Card>
        <CardHeader>
          <CardTitle className="text-base">学习概览（仅确认）</CardTitle>
          <CardDescription>来自当前确认评分、复习到期与错题聚合。</CardDescription>
        </CardHeader>
        <CardContent className="flex flex-wrap gap-4 text-sm">
          <span>确认作答：{statsQuery.data?.answer_count ?? '—'}</span>
          <span>正确率：{statsQuery.data ? `${Math.round(statsQuery.data.accuracy * 100)}%` : '—'}</span>
          <span>当前到期复习：{reviewQuery.data?.due_now ?? '—'}</span>
          <span>错题：{mistakesQuery.data?.total ?? '—'}</span>
          <a className="underline" href="/practice">练习</a>
          <a className="underline" href="/grading">阅卷</a>
          <a className="underline" href="/reviews">复习</a>
          <a className="underline" href="/statistics">统计</a>
        </CardContent>
      </Card>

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
            <CardDescription>当前阶段</CardDescription>
            <CardTitle className="flex items-center gap-2">
              <Activity className="size-4" />
              Phase 7 · v1.0.0
            </CardTitle>
          </CardHeader>
          <CardContent className="space-y-2 text-sm text-muted-foreground">
            <p>Phase 3–6：内容、资料/AI、学习与系统集成已接入</p>
            <p>Phase 7：Linux 便携包已验证；Windows 由 CI 构建</p>
            <p>旧项目数据不会被新实例自动打开</p>
          </CardContent>
        </Card>
      </section>

      <Card>
        <CardHeader>
          <CardTitle>已接入能力</CardTitle>
          <CardDescription>
            Phase 3–7 交付范围；外部引擎缺失或未实现能力会在导航与设置中明确标记。
          </CardDescription>
        </CardHeader>
        <CardContent className="grid gap-3 text-sm sm:grid-cols-2 lg:grid-cols-3">
          {[
            '资料上传与 PDF / Office / 图片解析',
            '真实 Poppler / Tesseract 诊断与 OCR',
            'AI Provider、模型、能力探测与用途绑定',
            '知识点提取与题目生成（必须人工审核）',
            '题目确认 / 驳回与审核记录',
            '持久化任务、SSE、取消与重启恢复',
            '题库、分类、知识点与标签管理',
            '7 种题型、版本历史与来源快照',
            'JSON / XLSX 与异步导入导出',
            '备份 / 恢复、统一设置与审计',
            'LAN Token、限流与 OpenAPI',
            'Linux 便携包与离线引擎配置',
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
