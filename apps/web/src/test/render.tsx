import type { ReactElement } from 'react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render } from '@testing-library/react'
import { AqbClientProvider } from '@/components/aqb-client-provider'
import type { AqbClient } from '@/lib/api-contract'

export function renderWithClient(ui: ReactElement, client: AqbClient) {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  })
  return {
    queryClient,
    ...render(
      <QueryClientProvider client={queryClient}>
        <AqbClientProvider client={client}>{ui}</AqbClientProvider>
      </QueryClientProvider>,
    ),
  }
}
