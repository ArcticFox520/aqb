import { createContext, useContext } from 'react'
import type { AqbClient } from './api-contract'

export const AqbClientContext = createContext<AqbClient | null>(null)

export function useAqbClient(): AqbClient {
  const client = useContext(AqbClientContext)
  if (client === null) {
    throw new Error('useAqbClient must be used inside AqbClientProvider')
  }
  return client
}
