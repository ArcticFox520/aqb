import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { AqbClientProvider } from '@/components/aqb-client-provider'
import { AqbClientError, type AqbClient } from '@/lib/api-contract'
import {
  makeMockClient,
  mockDocumentCapabilities,
  mockSettingsView,
} from '@/test/mock-client'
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
  beforeEach(() => {
    window.localStorage.clear()
  })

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


  it('edits unified settings with optimistic versions and shows audit records', async () => {
    const view = mockSettingsView()
    const updateBatch = vi.fn(async (request: {
      changes: Array<{ key: string; value: unknown; expected_version: number }>
    }) => {
      const next = mockSettingsView()
      for (const change of request.changes) {
        const entry = next.entries.find((item) => item.key === change.key)
        if (entry) {
          entry.value = change.value
          entry.version = change.expected_version + 1
          entry.updated_at = 1
        }
      }
      return next
    })
    renderSettings(
      makeMockClient({
        settings: {
          list: vi.fn(async () => view),
          updateBatch,
        },
      }),
    )

    expect(await screen.findByText('Schema 版本')).toBeInTheDocument()
    expect(screen.getByText('server')).toBeInTheDocument()
    expect(screen.getByText('loopback')).toBeInTheDocument()
    expect(screen.getByText(/版本 1，时区 Asia\/Shanghai/)).toBeInTheDocument()
    expect(screen.getByText(/初始 1 天/)).toBeInTheDocument()

    const input = await screen.findByLabelText('backup.retention_count')
    await userEvent.clear(input)
    await userEvent.type(input, '30')
    await userEvent.click(screen.getByRole('button', { name: '保存设置' }))
    await waitFor(() =>
      expect(updateBatch).toHaveBeenCalledWith({
        changes: [
          { key: 'backup.retention_count', value: 30, expected_version: 0 },
        ],
      }),
    )
    expect(
      await screen.findByText('设置已保存并写入审计。'),
    ).toBeInTheDocument()
    expect(await screen.findByText('最近设置审计')).toBeInTheDocument()
    expect(await screen.findByText(/http · v1/)).toBeInTheDocument()
  })

  it('shows LAN status, reveals/rotates tokens and stores the client token', async () => {
    const lanStatus = vi.fn(async () => ({
      lan_enabled: true,
      token_configured: true,
      token_rotatable: true,
      allowed_origins: ['http://localhost:5173'],
      lan_cidrs: ['192.168.0.0/16'],
      rate_limit_per_minute: 60,
      local_only_management: true,
    }))
    const lanToken = vi.fn(async () => ({ token: 'secret-token' }))
    const rotateLanToken = vi.fn(async () => ({ token: 'rotated-token' }))
    renderSettings(
      makeMockClient({
        security: { lanStatus, lanToken, rotateLanToken },
      }),
    )

    expect(await screen.findByText('LAN：已启用')).toBeInTheDocument()
    expect(screen.getByText('Token：已配置')).toBeInTheDocument()
    expect(screen.getByText('http://localhost:5173')).toBeInTheDocument()
    expect(screen.getByText('192.168.0.0/16')).toBeInTheDocument()
    expect(screen.getByText('限流：60 次/分钟')).toBeInTheDocument()

    await userEvent.click(
      screen.getByRole('button', { name: /查看当前 Token/ }),
    )
    expect(
      await screen.findByTestId('lan-token-value'),
    ).toHaveTextContent('secret-token')

    const tokenInput = screen.getByLabelText('LAN 客户端 Token')
    await userEvent.type(tokenInput, 'client-token')
    await userEvent.click(screen.getByRole('button', { name: '保存 Token' }))
    expect(screen.getByText('此浏览器已保存')).toBeInTheDocument()
    expect(window.localStorage.getItem('aqb-next.lan-token')).toBe(
      'client-token',
    )

    await userEvent.click(screen.getByRole('button', { name: '轮换 Token' }))
    await waitFor(() => expect(rotateLanToken).toHaveBeenCalledTimes(1))
    expect(
      await screen.findByTestId('lan-token-value'),
    ).toHaveTextContent('rotated-token')

    await userEvent.click(screen.getByRole('button', { name: '清除 Token' }))
    expect(screen.getByText('此浏览器未保存')).toBeInTheDocument()
    expect(window.localStorage.getItem('aqb-next.lan-token')).toBeNull()
    expect(screen.queryByTestId('lan-token-value')).not.toBeInTheDocument()
  })


  it('keeps the LAN client token input available when local-only status is forbidden', async () => {
    renderSettings(
      makeMockClient({
        security: {
          lanStatus: vi
            .fn()
            .mockRejectedValue(
              new AqbClientError('禁止访问', { code: 40301, status: 403 }),
            ),
        },
      }),
    )

    expect(
      await screen.findByText(/无法获取本机 LAN 安全状态/),
    ).toBeInTheDocument()
    const tokenInput = screen.getByLabelText('LAN 客户端 Token')
    await userEvent.type(tokenInput, 'lan-client-token')
    await userEvent.click(screen.getByRole('button', { name: '保存 Token' }))
    expect(screen.getByText('此浏览器已保存')).toBeInTheDocument()
    expect(window.localStorage.getItem('aqb-next.lan-token')).toBe(
      'lan-client-token',
    )
  })
