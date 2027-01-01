import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { AqbClientError } from '@/lib/api-contract'
import { makeMockClient, mockQuestionBank } from '@/test/mock-client'
import { renderWithClient } from '@/test/render'
import { QuestionBanksPage } from './question-banks-page'

function renderPage(client: ReturnType<typeof makeMockClient>) {
  return renderWithClient(<QuestionBanksPage />, client)
}

describe('QuestionBanksPage', () => {
  it('renders banks and queries the selected status filter', async () => {
    const list = vi.fn().mockResolvedValue({
      items: [mockQuestionBank({ name: 'Bank A' })],
      total: 1,
    })
    renderPage(makeMockClient({ questionBanks: { list } }))

    expect(await screen.findByText('Bank A')).toBeInTheDocument()
    expect(list).toHaveBeenCalledWith(undefined)

    await userEvent.selectOptions(screen.getByLabelText('状态筛选'), 'archived')
    await waitFor(() => expect(list).toHaveBeenCalledWith('archived'))
  })

  it('renders empty and error states', async () => {
    const empty = renderPage(
      makeMockClient({
        questionBanks: {
          list: vi.fn().mockResolvedValue({ items: [], total: 0 }),
        },
      }),
    )
    expect(await screen.findByText('暂无题库')).toBeInTheDocument()
    empty.unmount()

    renderPage(
      makeMockClient({
        questionBanks: {
          list: vi.fn().mockRejectedValue(new Error('题库加载失败')),
        },
      }),
    )
    expect(await screen.findByText('题库加载失败')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: '重试' })).toBeInTheDocument()
  })

  it('creates a bank with the full payload', async () => {
    const create = vi.fn().mockResolvedValue(mockQuestionBank())
    renderPage(
      makeMockClient({
        questionBanks: {
          list: vi.fn().mockResolvedValue({ items: [], total: 0 }),
          create,
        },
      }),
    )
    await screen.findByText('暂无题库')

    await userEvent.click(screen.getByRole('button', { name: '新建题库' }))
    const dialog = await screen.findByRole('dialog')
    await userEvent.type(within(dialog).getByLabelText('名称'), '新题库')
    await userEvent.type(within(dialog).getByLabelText('描述'), '描述')
    const sortOrder = within(dialog).getByLabelText('排序')
    await userEvent.clear(sortOrder)
    await userEvent.type(sortOrder, '2')
    await userEvent.click(within(dialog).getByRole('button', { name: '保存' }))

    await waitFor(() =>
      expect(create).toHaveBeenCalledWith({
        name: '新题库',
        description: '描述',
        sort_order: 2,
      }),
    )
  })

  it('edits a bank with expected revision and status', async () => {
    const bank = mockQuestionBank({
      name: '旧题库',
      description: '旧描述',
      revision: 3,
      status: 'active',
    })
    const update = vi.fn().mockResolvedValue({ ...bank, revision: 4 })
    renderPage(
      makeMockClient({
        questionBanks: {
          list: vi.fn().mockResolvedValue({ items: [bank], total: 1 }),
          update,
        },
      }),
    )
    expect(await screen.findByText('旧题库')).toBeInTheDocument()

    await userEvent.click(screen.getByRole('button', { name: '编辑 旧题库' }))
    const dialog = await screen.findByRole('dialog')
    const name = within(dialog).getByLabelText('名称')
    await userEvent.clear(name)
    await userEvent.type(name, '新题库')
    const description = within(dialog).getByLabelText('描述')
    await userEvent.clear(description)
    const sortOrder = within(dialog).getByLabelText('排序')
    await userEvent.clear(sortOrder)
    await userEvent.type(sortOrder, '5')
    await userEvent.selectOptions(
      within(dialog).getByLabelText('状态'),
      'archived',
    )
    await userEvent.click(within(dialog).getByRole('button', { name: '保存' }))

    await waitFor(() =>
      expect(update).toHaveBeenCalledWith('bank-1', {
        expected_revision: 3,
        name: '新题库',
        description: null,
        sort_order: 5,
        status: 'archived',
      }),
    )
  })

  it('sends expected revision on delete and shows the server conflict message', async () => {
    const bank = mockQuestionBank({ revision: 3 })
    const remove = vi
      .fn()
      .mockRejectedValue(
        new AqbClientError('题库仍有分类，不能删除', {
          code: 40901,
          status: 409,
        }),
      )
    renderPage(
      makeMockClient({
        questionBanks: {
          list: vi.fn().mockResolvedValue({ items: [bank], total: 1 }),
          delete: remove,
        },
      }),
    )
    expect(await screen.findByText('Mock Bank')).toBeInTheDocument()

    await userEvent.click(
      screen.getByRole('button', { name: '删除 Mock Bank' }),
    )
    const dialog = await screen.findByRole('alertdialog')
    await userEvent.click(within(dialog).getByRole('button', { name: '删除' }))

    await waitFor(() =>
      expect(remove).toHaveBeenCalledWith('bank-1', 3),
    )
    expect(
      await within(dialog).findByText('题库仍有分类，不能删除'),
    ).toBeInTheDocument()
  })
})
