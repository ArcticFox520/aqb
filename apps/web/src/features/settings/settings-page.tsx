import { useQuery } from '@tanstack/react-query'
import { Info, LockKeyhole, Server } from 'lucide-react'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { useAqbClient } from '@/lib/client-context'
import { isTauriRuntime } from '@/lib/client'
import { useDocumentCapabilities } from '@/features/documents/content-hooks'
import { LanSecurityCard } from './lan-security-card'
import { UnifiedSettingsCard } from './unified-settings-card'

function formatBytes(value: number): string {
  if (value < 1024) {
    return `${value} B`
  }
  if (value < 1024 * 1024) {
    return `${(value / 1024).toFixed(1)} KB`
  }
  return `${(value / (1024 * 1024)).toFixed(1)} MB`
}

export function SettingsPage() {
  const client = useAqbClient()
  const healthQuery = useQuery({
    queryKey: ['health'],
    queryFn: () => client.getHealth(),
  })
  const capabilitiesQuery = useDocumentCapabilities()
  const capabilities = capabilitiesQuery.data

  return (
    <div className="mx-auto flex max-w-4xl flex-col gap-6">
      <header className="space-y-1">
        <p className="text-[11px] font-medium tracking-[0.22em] text-muted-foreground uppercase">
          System
        </p>
        <h1 className="text-3xl font-semibold tracking-tight">设置</h1>
        <p className="text-sm leading-6 text-muted-foreground">
          统一管理学习、统计、备份、生成与 OCR
          设置，查看只读运行状态、设置审计与 LAN 访问控制。
        </p>
      </header>

      <div className="grid gap-4 md:grid-cols-2">
        <Card>
          <CardHeader>
            <CardDescription>入口模式</CardDescription>
            <CardTitle className="flex items-center gap-2">
              <Server className="size-4" />
              {isTauriRuntime() ? 'Tauri Commands Direct' : 'HTTP API'}
            </CardTitle>
          </CardHeader>
          <CardContent className="space-y-2 text-sm text-muted-foreground">
            <p>
              {isTauriRuntime()
                ? '桌面端通过 Tauri Commands 调用共享 Application。'
                : '浏览器端通过 /api/v1 调用 Axum。'}
            </p>
            <Badge variant="outline">默认回环；LAN 需显式启用 Token</Badge>
          </CardContent>
        </Card>

        <Card>
          <CardHeader>
            <CardDescription>健康版本</CardDescription>
            <CardTitle className="flex items-center gap-2">
              <Info className="size-4" />
              {healthQuery.data
                ? healthQuery.data.version
                : healthQuery.isError
                  ? '不可用'
                  : '加载中'}
            </CardTitle>
          </CardHeader>
          <CardContent className="text-sm text-muted-foreground">
            {healthQuery.isError
              ? '无法获取健康状态'
              : healthQuery.data?.status === 'degraded'
                ? '存储检查失败，设置暂时无法持久化。'
                : '设置白名单、持久化、版本校验与审计均已启用。'}
          </CardContent>
        </Card>
      </div>

      <Card>
        <CardHeader>
          <CardTitle>文档解析引擎</CardTitle>
          <CardDescription>
            Poppler / Tesseract 与解析限制（只读诊断）
          </CardDescription>
        </CardHeader>
        <CardContent className="space-y-3 text-sm">
          {capabilitiesQuery.isPending ? (
            <p className="text-muted-foreground">加载中…</p>
          ) : capabilitiesQuery.isError ? (
            <div className="flex flex-wrap items-center gap-2">
              <p role="alert" className="text-muted-foreground">
                无法获取解析引擎状态
              </p>
              <Button
                size="sm"
                variant="outline"
                onClick={() => void capabilitiesQuery.refetch()}
              >
                重试
              </Button>
            </div>
          ) : capabilities ? (
            <>
              <div className="flex flex-wrap items-center gap-2">
                <Badge
                  variant={
                    capabilities.poppler.available ? 'default' : 'destructive'
                  }
                >
                  Poppler：
                  {capabilities.poppler.available ? '可用' : '不可用'}
                </Badge>
                <Badge
                  variant={
                    capabilities.tesseract.available
                      ? 'default'
                      : 'destructive'
                  }
                >
                  Tesseract：
                  {capabilities.tesseract.available ? '可用' : '不可用'}
                </Badge>
                <span className="text-muted-foreground">
                  OCR 语言：
                  {capabilities.ocr_languages.length > 0
                    ? capabilities.ocr_languages.join(', ')
                    : '—'}
                </span>
              </div>
              {capabilities.poppler.message ? (
                <p className="text-muted-foreground">
                  Poppler 诊断：{capabilities.poppler.message}
                </p>
              ) : null}
              {capabilities.tesseract.message ? (
                <p className="text-muted-foreground">
                  Tesseract 诊断：{capabilities.tesseract.message}
                </p>
              ) : null}
              <dl className="grid gap-2 sm:grid-cols-2">
                <div>
                  <dt className="text-muted-foreground">最大文件</dt>
                  <dd>{formatBytes(capabilities.limits.max_file_bytes)}</dd>
                </div>
                <div>
                  <dt className="text-muted-foreground">最大请求</dt>
                  <dd>
                    {formatBytes(capabilities.limits.max_request_bytes)}
                  </dd>
                </div>
                <div>
                  <dt className="text-muted-foreground">最大页数</dt>
                  <dd>{capabilities.limits.max_pages}</dd>
                </div>
                <div>
                  <dt className="text-muted-foreground">分块上限</dt>
                  <dd>{capabilities.limits.chunk_max_chars} 字符</dd>
                </div>
                <div>
                  <dt className="text-muted-foreground">页文本上限</dt>
                  <dd>{capabilities.limits.max_page_text_chars} 字符</dd>
                </div>
                <div>
                  <dt className="text-muted-foreground">命令超时</dt>
                  <dd>{capabilities.limits.command_timeout_seconds} 秒</dd>
                </div>
                <div>
                  <dt className="text-muted-foreground">PDF DPI</dt>
                  <dd>{capabilities.limits.pdf_dpi}</dd>
                </div>
                <div>
                  <dt className="text-muted-foreground">默认 OCR 语言</dt>
                  <dd>{capabilities.limits.default_ocr_languages}</dd>
                </div>
              </dl>
            </>
          ) : null}
        </CardContent>
      </Card>

      <UnifiedSettingsCard />

      <Card>
        <CardHeader>
          <CardTitle className="flex items-center gap-2">
            <LockKeyhole className="size-4" />
            安全边界
          </CardTitle>
          <CardDescription>默认回环、显式 LAN 与实例隔离</CardDescription>
        </CardHeader>
        <CardContent className="space-y-2 text-sm text-muted-foreground">
          <p>服务器默认只绑定回环地址；非回环地址需显式启用 LAN 并配置 Token。</p>
          <p>
            LAN 模式使用 Bearer Token、CIDR/Origin 白名单与每客户端限流，Token
            不会出现在响应或日志中。
          </p>
          <p>新实例不读取旧 AQB 数据目录、旧 .env 或旧主密钥。</p>
        </CardContent>
      </Card>

      <LanSecurityCard />
    </div>
  )
}
