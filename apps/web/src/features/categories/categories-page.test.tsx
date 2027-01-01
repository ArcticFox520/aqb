import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { AqbClientError } from '@/lib/api-contract'
import { makeMockClient, mockCategory, mockQuestionBank } from '@/test/mock-client'
import { renderWithClient } from '@/test/render'
import { CategoriesPage } from './categories-page'

const bank = mockQuestionBank({ id: 'bank-1', name: 'Bank' })

function renderPage(client: ReturnType<typeof makeMockClient>) {
  return renderWithClient(<CategoriesPage />, client)
}

function bankList() {
  return vi.fn().mockResolvedValue({ items: [bank], total: 1 })
}

function selectOptionValues(select: HTMLElement): string[] {
  return Array.from((select as HTMLSelectElement).options).map(
    (option) => option.value,
  )
}

describe('CategoriesPage', () => {
  it('selects the first bank and renders the category tree', async () => {
    const list = vi.fn().mockResolvedValue({
      items: [
        mockCategory({ id: 'category-root', name: 'Root' }),
        mockCategory({
          id: 'category-child',
          parent_id: 'category-root',
          name: 'Child',
        }),
      ],
      total: 2,
    })
    renderPage(
      makeMockClient({
        questionBanks: { list: bankList() },
        categories: { list },
      }),
    )

    expect(await screen.findByText('Root')).toBeInTheDocument()
    expect(screen.getByText('Child')).toBeInTheDocument()
    expect(list).toHaveBeenCalledWith({ bank_id: 'bank-1' })
    expect(screen.getByLabelText('题库')).toHaveValue('bank-1')
    expect(
      document.querySelector('[data-tree-id="category-child"]'),
    ).toHaveAttribute('data-depth', '1')
  })

  it('requires a bank and shows empty category state', async () => {
    const categoriesList = vi.fn()
    const noBanks = renderPage(
      makeMockClient({
        questionBanks: {
          list: vi.fn().mockResolvedValue({ items: [], total: 0 }),
        },
        categories: { list: categoriesList },
      }),
    )
    expect(await screen.findByText('暂无题库')).toBeInTheDocument()
    expect(categoriesList).not.toHaveBeenCalled()
    noBanks.unmount()

    renderPage(
      makeMockClient({
        questionBanks: { list: bankList() },
        categories: {
          list: vi.fn().mockResolvedValue({ items: [], total: 0 }),
        },
      }),
    )
    expect(await screen.findByText('暂无分类')).toBeInTheDocument()
  })

  it('shows category load errors', async () => {
    renderPage(
      makeMockClient({
        questionBanks: { list: bankList() },
        categories: {
          list: vi.fn().mockRejectedValue(new Error('分类加载失败')),
        },
      }),
    )

    expect(await screen.findByText('分类加载失败')).toBeInTheDocument()
  })

  it('creates root and child categories with the full payload', async () => {
    const create = vi.fn().mockResolvedValue(mockCategory())
    renderPage(
      makeMockClient({
        questionBanks: { list: bankList() },
        categories: {
          list: vi.fn().mockResolvedValue({
            items: [
              mockCategory({ id: 'category-root', name: 'Root' }),
            ],
            total: 1,
          }),
          create,
        },
      }),
    )
    expect(await screen.findByText('Root')).toBeInTheDocument()

    await userEvent.click(screen.getByRole('button', { name: '新建分类' }))
    let dialog = await screen.findByRole('dialog')
    expect(
      within(dialog).getByLabelText('上级分类'),
    ).toHaveValue('')
    await userEvent.type(within(dialog).getByLabelText('名称'), '新分类')
    await userEvent.type(within(dialog).getByLabelText('描述'), '描述')
    const sortOrder = within(dialog).getByLabelText('排序')
    await userEvent.clear(sortOrder)
    await userEvent.type(sortOrder, '2')
    await userEvent.click(within(dialog).getByRole('button', { name: '保存' }))
    await waitFor(() =>
      expect(create).toHaveBeenNthCalledWith(1, {
        bank_id: 'bank-1',
        name: '新分类',
        description: '描述',
        sort_order: 2,
        parent_id: null,
      }),
    )
    await waitFor(() =>
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument(),
    )

    await userEvent.click(
      screen.getByRole('button', { name: '新建子分类 Root' }),
    )
    dialog = await screen.findByRole('dialog')
    expect(
      within(dialog).getByLabelText('上级分类'),
    ).toHaveValue('category-root')
    await userEvent.type(within(dialog).getByLabelText('名称'), '子分类')
    await userEvent.click(within(dialog).getByRole('button', { name: '保存' }))
    await waitFor(() =>
      expect(create).toHaveBeenNthCalledWith(2, {
        bank_id: 'bank-1',
        name: '子分类',
        description: null,
        sort_order: 0,
        parent_id: 'category-root',
      }),
    )
  })

  it('edits a category with expected revision and excludes self and descendants from parent options', async () => {
    const root = mockCategory({ id: 'category-root', name: 'Root' })
    const child = mockCategory({
      id: 'category-child',
      parent_id: 'category-root',
      name: 'Child',
    })
    const update = vi.fn().mockResolvedValue({ ...child, revision: 2 })
    renderPage(
      makeMockClient({
        questionBanks: { list: bankList() },
        categories: {
          list: vi.fn().mockResolvedValue({
            items: [root, child],
            total: 2,
          }),
          update,
        },
      }),
    )
    expect(await screen.findByText('Root')).toBeInTheDocument()

    await userEvent.click(screen.getByRole('button', { name: '编辑 Root' }))
    let dialog = await screen.findByRole('dialog')
    expect(
      selectOptionValues(within(dialog).getByLabelText('上级分类')),
    ).toEqual([''])
    await userEvent.click(
      within(dialog).getByRole('button', { name: '取消' }),
    )
    await waitFor(() =>
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument(),
    )

    await userEvent.click(screen.getByRole('button', { name: '编辑 Child' }))
    dialog = await screen.findByRole('dialog')
    expect(
      selectOptionValues(within(dialog).getByLabelText('上级分类')),
    ).toEqual(['', 'category-root'])
    const name = within(dialog).getByLabelText('名称')
    await userEvent.clear(name)
    await userEvent.type(name, '更新分类')
    await userEvent.click(within(dialog).getByRole('button', { name: '保存' }))

    await waitFor(() =>
      expect(update).toHaveBeenCalledWith('category-child', {
        expected_revision: 1,
        name: '更新分类',
        description: null,
        sort_order: 0,
        parent_id: 'category-root',
      }),
    )
  })

  it('sends expected revision on delete and shows the server conflict message', async () => {
    const root = mockCategory({ id: 'category-root', name: 'Root' })
    const child = mockCategory({
      id: 'category-child',
      parent_id: 'category-root',
      name: 'Child',
    })
    const remove = vi
      .fn()
      .mockRejectedValue(
        new AqbClientError('分类仍有子分类，不能删除', {
          code: 40901,
          status: 409,
        }),
      )
    renderPage(
      makeMockClient({
        questionBanks: { list: bankList() },
        categories: {
          list: vi.fn().mockResolvedValue({
            items: [root, child],
            total: 2,
          }),
          delete: remove,
        },
      }),
    )
    expect(await screen.findByText('Root')).toBeInTheDocument()

    await userEvent.click(screen.getByRole('button', { name: '删除 Root' }))
    const dialog = await screen.findByRole('alertdialog')
    await userEvent.click(within(dialog).getByRole('button', { name: '删除' }))

    await waitFor(() =>
      expect(remove).toHaveBeenCalledWith('category-root', 1),
    )
    expect(
      await within(dialog).findByText('分类仍有子分类，不能删除'),
    ).toBeInTheDocument()
  })
})
