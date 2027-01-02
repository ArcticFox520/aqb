import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { KeyRound, RefreshCw, ShieldCheck } from 'lucide-react'
import { useState } from 'react'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Skeleton } from '@/components/ui/skeleton'
import { getAuthToken, setAuthToken } from '@/lib/auth-token'
import { useAqbClient } from '@/lib/client-context'
import { isTauriRuntime } from '@/lib/client'

const securityKeys = {
  lan: ['security', 'lan'] as const,
}

function messageOf(error: unknown): string {
  if (error instanceof Error) {
    return error.message
  }
  return String(error)
}

export function LanSecurityCard() {
  const client = useAqbClient()
  const queryClient = useQueryClient()
  const [storedToken, setStoredToken] = useState<string | null>(() =>
    getAuthToken(),
  )
  const [tokenInput, setTokenInput] = useState('')
  const [revealedToken, setRevealedToken] = useState<string | null>(null)
  const [actionError, setActionError] = useState<string | null>(null)
  const [actionMessage, setActionMessage] = useState<string | null>(null)

  const statusQuery = useQuery({
    queryKey: securityKeys.lan,
    queryFn: () => client.security.lanStatus(),
  })
  const tokenMutation = useMutation({
    mutationFn: () => client.security.lanToken(),
    onSuccess: (data) => {
      setRevealedToken(data.token)
      setActionError(null)
      setActionMessage(null)
    },
    onError: (error) => {
      setActionError(messageOf(error))
    },
  })
  const rotateMutation = useMutation({
    mutationFn: () => client.security.rotateLanToken(),
    onSuccess: (data) => {
      setRevealedToken(data.token)
      setTokenInput(data.token)
      setActionError(null)
      setActionMessage('Token 已轮换；旧 Token 立即失效，请重新保存到 LAN 客户端。')
      void queryClient.invalidateQueries({ queryKey: securityKeys.lan })
    },
    onError: (error) => {
      setActionError(messageOf(error))
    },
  })

  const saveToken = () => {
    const trimmed = tokenInput.trim()
    if (trimmed === '') {
      setActionError('Token 不能为空')
      setActionMessage(null)
      return
    }
    setAuthToken(trimmed)
    setStoredToken(trimmed)
    setTokenInput('')
    setActionError(null)
    setActionMessage('已保存到当前浏览器，正在重新加载请求。')
    void queryClient.invalidateQueries()
  }

  const clearToken = () => {
    setAuthToken(null)
    setStoredToken(null)
    setRevealedToken(null)
    setTokenInput('')
    setActionError(null)
    setActionMessage('已清除当前浏览器保存的 Token。')
    void queryClient.invalidateQueries()
  }

  const tauri = isTauriRuntime()
  const status = statusQuery.data

  return (
    <Card>
      <CardHeader>
        <CardTitle className="flex items-center gap-2">
          <ShieldCheck className="size-4" />
          LAN 访问控制
        </CardTitle>
        <CardDescription>
          Bearer Token、Origin/CORS、CIDR 与限流状态；Token 仅可在服务器本机查看与轮换。
        </CardDescription>
      </CardHeader>
      <CardContent className="space-y-4 text-sm">
        {tauri ? (
          <p className="text-muted-foreground">
            桌面端不运行局域网 HTTP 服务，因此不提供 LAN Token、Origin/CORS
            或限流配置。
          </p>
        ) : (
          <>
            {statusQuery.isPending ? (
              <Skeleton className="h-20 w-full" />
            ) : statusQuery.isError ? (
              <div className="flex flex-wrap items-center gap-2">
                <p role="alert" className="text-muted-foreground">
                  无法获取本机 LAN 安全状态（LAN
                  客户端无法访问本机管理接口；可先保存下方 Token 后重试）：
                  {messageOf(statusQuery.error)}
                </p>
                <Button
                  size="sm"
                  variant="outline"
                  onClick={() => void statusQuery.refetch()}
                >
                  重试
                </Button>
              </div>
            ) : status ? (
              <>
                <div className="flex flex-wrap items-center gap-2">
                  <Badge variant={status.lan_enabled ? 'default' : 'outline'}>
                    LAN：{status.lan_enabled ? '已启用' : '未启用（仅回环）'}
                  </Badge>
                  <Badge
                    variant={
                      status.token_configured ? 'default' : 'destructive'
                    }
                  >
                    Token：{status.token_configured ? '已配置' : '未配置'}
                  </Badge>
                  <Badge variant="outline">
                    限流：{status.rate_limit_per_minute} 次/分钟
                  </Badge>
                  {status.local_only_management ? (
                    <Badge variant="outline">管理仅本机</Badge>
                  ) : null}
                </div>
                <dl className="grid gap-2 sm:grid-cols-2">
                  <div>
                    <dt className="text-muted-foreground">允许的 Origin</dt>
                    <dd>
                      {status.allowed_origins.length > 0
                        ? status.allowed_origins.join(', ')
                        : '同源请求（同 Host）'}
                    </dd>
                  </div>
                  <div>
                    <dt className="text-muted-foreground">允许的 CIDR</dt>
                    <dd>
                      {status.lan_cidrs.length > 0
                        ? status.lan_cidrs.join(', ')
                        : '默认私网范围'}
                    </dd>
                  </div>
                </dl>

                <div className="flex flex-wrap items-center gap-2">
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={
                      !status.token_configured || tokenMutation.isPending
                    }
                    onClick={() => tokenMutation.mutate()}
                  >
                    <KeyRound className="size-4" />
                    查看当前 Token
                  </Button>
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={
                      !status.token_rotatable || rotateMutation.isPending
                    }
                    onClick={() => rotateMutation.mutate()}
                  >
                    <RefreshCw className="size-4" />
                    轮换 Token
                  </Button>
                </div>
              </>
            ) : null}

            {revealedToken && (
              <div className="space-y-1">
                <Label>当前 Token（仅本机可见）</Label>
                <code
                  data-testid="lan-token-value"
                  className="block overflow-x-auto rounded-md bg-muted px-2 py-1 font-mono text-xs break-all"
                >
                  {revealedToken}
                </code>
              </div>
            )}

            <div className="space-y-2 rounded-md border p-3">
              <div className="flex flex-wrap items-center gap-2">
                <Label htmlFor="lan-token-input">LAN 客户端 Token</Label>
                <Badge variant={storedToken ? 'default' : 'outline'}>
                  {storedToken ? '此浏览器已保存' : '此浏览器未保存'}
                </Badge>
              </div>
              <p className="text-xs text-muted-foreground">
                浏览器以 LAN 地址访问服务器时，请求会附带这里保存的 Bearer
                Token。
              </p>
              <div className="flex flex-wrap items-center gap-2">
                <Input
                  id="lan-token-input"
                  type="password"
                  value={tokenInput}
                  onChange={(event) => setTokenInput(event.target.value)}
                  placeholder="粘贴服务器 secrets/lan.token 或本机显示的 Token"
                  className="min-w-[220px] flex-1"
                />
                <Button size="sm" onClick={saveToken}>
                  保存 Token
                </Button>
                <Button size="sm" variant="outline" onClick={clearToken}>
                  清除 Token
                </Button>
              </div>
            </div>

            {actionError && (
              <p role="alert" className="text-sm text-destructive">
                {actionError}
              </p>
            )}
            {actionMessage && (
              <p role="status" className="text-sm text-muted-foreground">
                {actionMessage}
              </p>
            )}
          </>
        )}
      </CardContent>
    </Card>
  )
}
