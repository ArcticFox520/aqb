import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { AqbClientProvider } from '@/components/aqb-client-provider'
import type { AqbClient } from '@/lib/api-contract'
import { makeMockClient, mockDocumentCapabilities } from '@/test/mock-client'
import { SettingsPage } from './settings-page'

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
    renderSettings(makeMockClient())

    expect(await screen.findByText('0.1.0')).toBeInTheDocument()
  })

  it('shows unavailable instead of an endless loading label on failure', async () => {
    renderSettings(
      makeMockClient({
        getHealth: vi.fn().mockRejectedValue(new Error('backend unavailable')),
      }),
    )

    expect(await screen.findByText('不可用')).toBeInTheDocument()
    expect(screen.getByText('无法获取健康状态')).toBeInTheDocument()
    expect(screen.queryByText('加载中')).not.toBeInTheDocument()
  })

  it('renders read-only document parser diagnostics', async () => {
    renderSettings(
      makeMockClient({
        documents: {
          capabilities: vi.fn(async () =>
            mockDocumentCapabilities({
              poppler: {
                available: true,
                version: '24.01',
                message: null,
              },
              tesseract: {
                available: false,
                version: null,
                message: 'tesseract not found',
              },
              ocr_languages: ['eng', 'chi_sim'],
            }),
          ),
        },
      }),
    )

    expect(await screen.findByText('Poppler：可用')).toBeInTheDocument()
    expect(screen.getByText('Tesseract：不可用')).toBeInTheDocument()
    expect(screen.getByText('OCR 语言：eng, chi_sim')).toBeInTheDocument()
    expect(
      screen.getByText('Tesseract 诊断：tesseract not found'),
    ).toBeInTheDocument()
    expect(screen.getByText('默认 OCR 语言')).toBeInTheDocument()
    expect(screen.getByText('chi_sim+eng')).toBeInTheDocument()
  })

  it('degrades parser diagnostics on failure and retries on demand', async () => {
    const capabilities = vi
      .fn()
      .mockRejectedValue(new Error('engine unavailable'))
    renderSettings(makeMockClient({ documents: { capabilities } }))

    expect(
      await screen.findByText('无法获取解析引擎状态'),
    ).toBeInTheDocument()
    const calls = capabilities.mock.calls.length
    await userEvent.click(screen.getByRole('button', { name: '重试' }))
    await waitFor(() =>
      expect(capabilities.mock.calls.length).toBe(calls + 1),
    )
  })
})
