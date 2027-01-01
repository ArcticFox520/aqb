import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { AqbClientError } from '@/lib/api-contract'
import type { DocumentFilter } from '@/lib/contracts/documents'
import {
  makeMockClient,
  mockDocument,
  mockQuestionBank,
} from '@/test/mock-client'
import { renderWithClient } from '@/test/render'
import { DocumentsPage } from './documents-page'

const DEFAULT_FILTER: DocumentFilter = {
  page: 1,
  page_size: 20,
}

function renderPage(client: ReturnType<typeof makeMockClient>) {
  return renderWithClient(<DocumentsPage />, client)
}

function lastFilter(list: ReturnType<typeof vi.fn>): DocumentFilter {
  const calls = list.mock.calls
  return calls[calls.length - 1]?.[0] as DocumentFilter
}

describe('DocumentsPage', () => {
  it('requests the default filter and paginates on the server', async () => {
    const first = mockDocument({
      id: 'document-1',
      title: '线性代数讲义',
      parsed_page_count: 3,
      page_count: 4,
      latest_job_id: 'job-abcdefghijklmnop',
    })
    const second = mockDocument({ id: 'document-2', title: '第二份资料' })
    const list = vi.fn(async (filter?: DocumentFilter) =>
      filter?.page === 2
        ? { items: [second], total: 45, page: 2, page_size: 20 }
        : { items: [first], total: 45, page: 1, page_size: 20 },
    )
    renderPage(makeMockClient({ documents: { list } }))

    expect(await screen.findByText('线性代数讲义')).toBeInTheDocument()
    expect(list).toHaveBeenCalledWith(DEFAULT_FILTER)
    expect(
      within(
        screen.getByText('线性代数讲义').closest('tr') as HTMLElement,
      ).getByText('已解析'),
    ).toBeInTheDocument()
    expect(screen.getByText('3 / 4')).toBeInTheDocument()
    expect(screen.getByText('job-abcd')).toBeInTheDocument()
    expect(screen.getByText('共 45 份资料')).toBeInTheDocument()
    expect(screen.getByText('第 1 / 3 页')).toBeInTheDocument()
    expect(
      screen.getByRole('link', { name: '线性代数讲义' }),
    ).toHaveAttribute('href', '/documents/document-1')

    await userEvent.click(screen.getByRole('button', { name: '下一页' }))

    await waitFor(() =>
      expect(list).toHaveBeenCalledWith({
        ...DEFAULT_FILTER,
        page: 2,
      }),
    )
    expect(await screen.findByText('第二份资料')).toBeInTheDocument()
    expect(screen.getByText('第 2 / 3 页')).toBeInTheDocument()
  })

  it('sends status, bank, search and include_deleted filters and resets page', async () => {
    const bank = mockQuestionBank({ id: 'bank-1', name: '高数题库' })
    const list = vi.fn(async () => ({
      items: [mockDocument({ id: 'document-1' })],
      total: 45,
      page: 1,
      page_size: 20,
    }))
    const client = makeMockClient({
      documents: { list },
      questionBanks: {
        list: vi.fn(async () => ({ items: [bank], total: 1 })),
      },
    })
    renderPage(client)

    await screen.findByText('Mock Document')
    await userEvent.click(screen.getByRole('button', { name: '下一页' }))
    await waitFor(() => expect(lastFilter(list).page).toBe(2))

    await userEvent.selectOptions(
      screen.getByLabelText('状态'),
      'failed',
    )
    await waitFor(() =>
      expect(list).toHaveBeenCalledWith({
        ...DEFAULT_FILTER,
        page: 1,
        status: 'failed',
      }),
    )

    await userEvent.selectOptions(
      screen.getByLabelText('题库'),
      'bank-1',
    )
    await waitFor(() =>
      expect(lastFilter(list)).toMatchObject({
        page: 1,
        status: 'failed',
        bank_id: 'bank-1',
      }),
    )

    await userEvent.type(screen.getByLabelText('搜索'), '线代')
    await waitFor(() =>
      expect(lastFilter(list)).toMatchObject({
        page: 1,
        status: 'failed',
        bank_id: 'bank-1',
        q: '线代',
      }),
    )

    await userEvent.click(
      screen.getByRole('checkbox', { name: '包含已删除' }),
    )
    await waitFor(() =>
      expect(lastFilter(list)).toMatchObject({
        page: 1,
        include_deleted: true,
      }),
    )
  })

  it('shows the empty state and retries a failed list request', async () => {
    const empty = renderPage(makeMockClient())
    expect(await screen.findByText('暂无资料')).toBeInTheDocument()
    empty.unmount()

    const list = vi.fn().mockRejectedValue(new Error('资料服务不可用'))
    renderPage(makeMockClient({ documents: { list } }))
    expect(await screen.findByText('资料服务不可用')).toBeInTheDocument()
    const calls = list.mock.calls.length
    await userEvent.click(screen.getByRole('button', { name: '重试' }))
    await waitFor(() => expect(list.mock.calls.length).toBe(calls + 1))
  })

  it('reads a selected file as Base64 and submits the upload payload', async () => {
    const bank = mockQuestionBank({ id: 'bank-1', name: '高数题库' })
    const list = vi.fn(async () => ({
      items: [],
      total: 0,
      page: 1,
      page_size: 20,
    }))
    const create = vi.fn(async () => mockDocument({ title: '线性代数' }))
    renderPage(
      makeMockClient({
        documents: { list, create },
        questionBanks: {
          list: vi.fn(async () => ({ items: [bank], total: 1 })),
        },
      }),
    )
    await screen.findByText('暂无资料')

    await userEvent.click(screen.getByRole('button', { name: '上传资料' }))
    const dialog = await screen.findByRole('dialog')
    const file = new File(['hello'], 'lecture.pdf', {
      type: 'application/pdf',
    })
    await userEvent.upload(within(dialog).getByLabelText('文件'), file)
    await userEvent.type(
      within(dialog).getByLabelText('标题'),
      '线性代数',
    )
    await userEvent.selectOptions(
      within(dialog).getByLabelText('题库'),
      'bank-1',
    )

    await userEvent.click(within(dialog).getByRole('button', { name: '上传' }))

    await waitFor(() =>
      expect(create).toHaveBeenCalledWith({
        filename: 'lecture.pdf',
        content_base64: 'aGVsbG8=',
        title: '线性代数',
        bank_id: 'bank-1',
        auto_parse: true,
      }),
    )
    await waitFor(() =>
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument(),
    )
    await waitFor(() =>
      expect(list.mock.calls.length).toBeGreaterThanOrEqual(2),
    )
  })

  it('sends auto_parse=false when the checkbox is unchecked', async () => {
    const create = vi.fn(async () => mockDocument())
    renderPage(makeMockClient({ documents: { create } }))
    await screen.findByText('暂无资料')

    await userEvent.click(screen.getByRole('button', { name: '上传资料' }))
    const dialog = await screen.findByRole('dialog')
    await userEvent.upload(
      within(dialog).getByLabelText('文件'),
      new File(['hello'], 'lecture.pdf', { type: 'application/pdf' }),
    )
    await userEvent.click(
      within(dialog).getByRole('checkbox', { name: '上传后自动解析' }),
    )
    await userEvent.click(within(dialog).getByRole('button', { name: '上传' }))

    await waitFor(() =>
      expect(create).toHaveBeenCalledWith({
        filename: 'lecture.pdf',
        content_base64: 'aGVsbG8=',
        title: null,
        bank_id: null,
        auto_parse: false,
      }),
    )
  })

  it('rejects unsupported files before reading or submitting', async () => {
    const user = userEvent.setup({ applyAccept: false })
    const create = vi.fn(async () => mockDocument())
    renderPage(makeMockClient({ documents: { create } }))
    await screen.findByText('暂无资料')

    await user.click(screen.getByRole('button', { name: '上传资料' }))
    const dialog = await screen.findByRole('dialog')
    await user.upload(
      within(dialog).getByLabelText('文件'),
      new File(['plain'], 'notes.txt', { type: 'text/plain' }),
    )
    await user.click(within(dialog).getByRole('button', { name: '上传' }))

    expect(
      await within(dialog).findByText('不支持的文件类型'),
    ).toBeInTheDocument()
    expect(create).not.toHaveBeenCalled()
  })

  it('shows the server error and keeps the dialog open on upload failure', async () => {
    const create = vi
      .fn()
      .mockRejectedValue(
        new AqbClientError('文件超过大小限制', {
          code: 41300,
          status: 413,
        }),
      )
    renderPage(makeMockClient({ documents: { create } }))
    await screen.findByText('暂无资料')

    await userEvent.click(screen.getByRole('button', { name: '上传资料' }))
    const dialog = await screen.findByRole('dialog')
    await userEvent.upload(
      within(dialog).getByLabelText('文件'),
      new File(['hello'], 'lecture.pdf', { type: 'application/pdf' }),
    )
    await userEvent.click(within(dialog).getByRole('button', { name: '上传' }))

    expect(
      await within(dialog).findByRole('alert'),
    ).toHaveTextContent('文件超过大小限制')
    expect(screen.getByRole('dialog')).toBeInTheDocument()
  })
})
