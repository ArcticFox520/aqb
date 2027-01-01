import { invoke } from '@tauri-apps/api/core'
import type { AqbClient, AppInfo, HealthReport } from './api-contract'

export class TauriAqbClient implements AqbClient {
  getInfo(): Promise<AppInfo> {
    return invoke<AppInfo>('app_info')
  }

  getHealth(): Promise<HealthReport> {
    return invoke<HealthReport>('health')
  }
}
