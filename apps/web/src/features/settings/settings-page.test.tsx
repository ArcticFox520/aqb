import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import { AqbClientProvider } from '@/components/aqb-client-provider'
import type { AqbClient } from '@/lib/api-contract'
import { SettingsPage } from './settings-page'

function makeClient(overrides: Partial<AqbClient> = {}): AqbClient {
  return {
    getHealth: vi.fn().mockResolvedValue({ status: 'ok', version: '0.1.0' }),
    getInfo: vi.fn().mockResolvedValue({ name: 'AQB Next', version: '0.1.0' }),
    ...overrides,
  }
}

function renderSettings(client: AqbClient) {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  })
  return render(
    <QueryClientProvider client={queryClient}>
      <AqbClientProvider client={client}>
        <SettingsPage />
      </AqbClientProvider>
    </QueryClientProvider>,
  )
}

describe('SettingsPage', () => {
  it('renders the live health version', async () => {
    renderSettings(makeClient())

    expect(await screen.findByText('0.1.0')).toBeInTheDocument()
  })

  it('shows unavailable instead of an endless loading label on failure', async () => {
    renderSettings(
      makeClient({
        getHealth: vi.fn().mockRejectedValue(new Error('backend unavailable')),
      }),
    )

    expect(await screen.findByText('不可用')).toBeInTheDocument()
    expect(screen.getByText('无法获取健康状态')).toBeInTheDocument()
    expect(screen.queryByText('加载中')).not.toBeInTheDocument()
  })
})
