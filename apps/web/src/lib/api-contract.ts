export interface AppInfo {
  name: string
  version: string
}

export type HealthStatus = 'ok' | 'degraded'

export interface HealthReport {
  status: HealthStatus
  version: string
}

export interface ApiEnvelope<T> {
  code: number
  message: string
  data: T
  request_id?: string
}

export interface AqbClient {
  getInfo(): Promise<AppInfo>
  getHealth(): Promise<HealthReport>
}

export class AqbClientError extends Error {
  readonly code: number | null
  readonly requestId: string | null
  readonly status: number
  readonly data: unknown

  constructor(
    message: string,
    options: {
      code?: number | null
      requestId?: string | null
      status?: number
      data?: unknown
    } = {},
  ) {
    super(message)
    this.name = 'AqbClientError'
    this.code = options.code ?? null
    this.requestId = options.requestId ?? null
    this.status = options.status ?? 0
    this.data = options.data ?? null
  }
}
