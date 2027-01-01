import {
  AqbClientError,
  type ApiEnvelope,
  type AqbClient,
  type AppInfo,
  type HealthReport,
} from './api-contract'

function isEnvelope(value: unknown): value is ApiEnvelope<unknown> {
  return (
    typeof value === 'object' &&
    value !== null &&
    'code' in value &&
    typeof value.code === 'number' &&
    'message' in value &&
    typeof value.message === 'string' &&
    'data' in value
  )
}

export class HttpAqbClient implements AqbClient {
  private readonly baseUrl: string

  constructor(baseUrl = '/api/v1') {
    this.baseUrl = baseUrl.replace(/\/$/, '')
  }

  async getInfo(): Promise<AppInfo> {
    return this.request<AppInfo>('/info')
  }

  async getHealth(): Promise<HealthReport> {
    return this.request<HealthReport>('/health')
  }

  private async request<T>(path: string): Promise<T> {
    let response: Response
    try {
      response = await fetch(`${this.baseUrl}${path}`, {
        method: 'GET',
        credentials: 'same-origin',
        headers: { Accept: 'application/json' },
      })
    } catch {
      throw new AqbClientError('无法连接服务器，请确认服务已启动')
    }

    const payload: unknown = await response.json().catch(() => null)
    const envelope = isEnvelope(payload) ? payload : null
    if (!response.ok || envelope === null || envelope.code !== 0) {
      throw new AqbClientError(
        envelope?.message ?? `请求失败（HTTP ${response.status}）`,
        {
          code: envelope?.code ?? null,
          requestId:
            envelope?.request_id ?? response.headers.get('X-Request-ID'),
          status: response.status,
          data: envelope?.data ?? null,
        },
      )
    }
    return envelope.data as T
  }
}
