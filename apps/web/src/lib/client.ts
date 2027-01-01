import type { AqbClient } from './api-contract'
import { HttpAqbClient } from './http-client'
import { TauriAqbClient } from './tauri-client'

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
}

export function createAqbClient(): AqbClient {
  return isTauriRuntime() ? new TauriAqbClient() : new HttpAqbClient()
}
