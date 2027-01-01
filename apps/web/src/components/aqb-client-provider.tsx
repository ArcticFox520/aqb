import type { PropsWithChildren } from 'react'
import type { AqbClient } from '@/lib/api-contract'
import { AqbClientContext } from '@/lib/client-context'

type AqbClientProviderProps = PropsWithChildren<{ client: AqbClient }>

export function AqbClientProvider({
  client,
  children,
}: AqbClientProviderProps) {
  return (
    <AqbClientContext.Provider value={client}>
      {children}
    </AqbClientContext.Provider>
  )
}
