import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import { AqbClientProvider } from '@/components/aqb-client-provider'
import type { AqbClient } from '@/lib/api-contract'
import { makeMockClient } from '@/test/mock-client'
import { DashboardPage } from './dashboard-page'

function renderDashboard(client: AqbClient) {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  })
  return render(
    <QueryClientProvider client={queryClient}>
      <AqbClientProvider client={client}>
        <DashboardPage />
      </AqbClientProvider>
    </QueryClientProvider>,
  )
}

describe('DashboardPage', () => {
  it('renders application info and live health from the client', async () => {
    renderDashboard(makeMockClient())

    expect(await screen.findByText('AQB Next')).toBeInTheDocument()
    expect(await screen.findByText('运行正常')).toBeInTheDocument()
    expect(screen.getAllByText(/版本 0\.1\.0/).length).toBeGreaterThan(0)
  })

  it('renders a recoverable error when the health request fails', async () => {
    renderDashboard(
      makeMockClient({
        getHealth: vi.fn().mockRejectedValue(new Error('backend unavailable')),
      }),
    )

    expect(await screen.findByText('无法获取健康状态')).toBeInTheDocument()
  })

  it('renders degraded health distinctly from healthy', async () => {
    renderDashboard(
      makeMockClient({
        getHealth: vi
          .fn()
          .mockResolvedValue({ status: 'degraded', version: '0.1.0' }),
      }),
    )

    expect(await screen.findByText('运行降级')).toBeInTheDocument()
    expect(screen.queryByText('运行正常')).not.toBeInTheDocument()
    expect(
      screen.getByText('存储检查失败，已进入降级模式'),
    ).toBeInTheDocument()
  })
})
