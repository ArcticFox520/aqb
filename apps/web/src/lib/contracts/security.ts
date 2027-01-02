export interface LanStatusView {
  lan_enabled: boolean
  token_configured: boolean
  token_rotatable: boolean
  allowed_origins: string[]
  lan_cidrs: string[]
  rate_limit_per_minute: number
  local_only_management: boolean
}

export interface LanTokenView {
  token: string
}
