import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { AqbClientError } from '@/lib/api-contract'
import type { KnowledgePointFilter } from '@/lib/contracts/content'
import {
  makeMockClient,
  mockKnowledgePoint,
  mockQuestionBank,
} from '@/test/mock-client'
import { renderWithClient } from '@/test/render'
import { KnowledgePointsPage } from './knowledge-points-page'

const bank = mockQuestionBank({ id: 'bank-1', name: 'Bank' })

function bankList() {
  return vi.fn().mockResolvedValue({ items: [bank], total: 1 })
}

function renderPage(client: ReturnType<typeof makeMockClient>) {
  return renderWithClient(<KnowledgePointsPage />, client)
}

function selectOptionValues(select: HTMLElement): string[] {
  return Array.from((select as HTMLSelectElement).options).map(
    (option) => option.value,
  )
}

describe('KnowledgePointsPage', () => {
  it('renders the active tree, filters statuses, and shows merged nodes read-only with source fields', async () => {
    const source = mockKnowledgePoint({
      id: 'kp-source',
      name: 'Source',
      revision: 2,
    })
    const child = mockKnowledgePoint({
      id: 'kp-child',
      parent_id: 'kp-source',
      name: 'Child',
    })
    const merged = mockKnowledgePoint({
      id: 'kp-merged',
      name: 'Merged Node',
      status: 'merged',
      merged_into_id: 'kp-target',
      source_document_id: 'doc-1',
      source_page_numbers: [1, 2],
      source_excerpt: '摘录',
    })
    const list = vi.fn(
      async (filter?: KnowledgePointFilter | null) =>
        filter?.status === 'merged'
          ? { items: [merged], total: 1 }
          : { items: [source, child], total: 2 },
    )
    renderPage(
      makeMockClient({
        questionBanks: { list: bankList() },
        knowledgePoints: { list },
      }),
    )

    expect(await screen.findByText('Source')).toBeInTheDocument()
    expect(screen.getByText('Child')).toBeInTheDocument()
    expect(list).toHaveBeenCalledWith({
      bank_id: 'bank-1',
      status: 'active',
      include_deleted: false,
    })
    expect(
      document.querySelector('[data-tree-id="kp-child"]'),
    ).toHaveAttribute('data-depth', '1')

    await userEvent.selectOptions(screen.getByLabelText('状态筛选'), 'merged')
    expect(await screen.findByText('Merged Node')).toBeInTheDocument()
    expect(list).toHaveBeenCalledWith({
      bank_id: 'bank-1',
      status: 'merged',
      include_deleted: false,
    })
    const mergedItem = document.querySelector(
      '[data-tree-id="kp-merged"]',
    ) as HTMLElement
    expect(within(mergedItem).getByText('已合并')).toBeInTheDocument()
    expect(
      within(mergedItem).getByText('来源资料: doc-1'),
    ).toBeInTheDocument()
    expect(
      within(mergedItem).getByText('来源页码: 1, 2'),
    ).toBeInTheDocument()
    expect(within(mergedItem).getByText('来源摘录: 摘录')).toBeInTheDocument()
    expect(
      screen.queryByRole('button', { name: '编辑 Merged Node' }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole('button', { name: '删除 Merged Node' }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole('button', { name: '合并 Merged Node' }),
    ).not.toBeInTheDocument()
  })

  it('shows empty and error states', async () => {
    const empty = renderPage(
      makeMockClient({
        questionBanks: { list: bankList() },
        knowledgePoints: {
          list: vi.fn().mockResolvedValue({ items: [], total: 0 }),
        },
      }),
    )
    expect(await screen.findByText('暂无知识点')).toBeInTheDocument()
    empty.unmount()

    renderPage(
      makeMockClient({
        questionBanks: { list: bankList() },
        knowledgePoints: {
          list: vi.fn().mockRejectedValue(new Error('知识点加载失败')),
        },
      }),
    )
    expect(await screen.findByText('知识点加载失败')).toBeInTheDocument()
  })

  it('creates a child knowledge point with the full payload', async () => {
    const source = mockKnowledgePoint({
      id: 'kp-source',
      name: 'Source',
    })
    const create = vi.fn().mockResolvedValue(mockKnowledgePoint())
    renderPage(
      makeMockClient({
        questionBanks: { list: bankList() },
        knowledgePoints: {
          list: vi.fn().mockResolvedValue({ items: [source], total: 1 }),
          create,
        },
      }),
    )
    expect(await screen.findByText('Source')).toBeInTheDocument()

    await userEvent.click(
      screen.getByRole('button', { name: '新建子知识点 Source' }),
    )
    const dialog = await screen.findByRole('dialog')
    expect(
      within(dialog).getByLabelText('上级知识点'),
    ).toHaveValue('kp-source')
    await userEvent.type(within(dialog).getByLabelText('名称'), '新知识点')
    await userEvent.type(within(dialog).getByLabelText('描述'), '说明')
    const sortOrder = within(dialog).getByLabelText('排序')
    await userEvent.clear(sortOrder)
    await userEvent.type(sortOrder, '1')
    await userEvent.click(within(dialog).getByRole('button', { name: '保存' }))

    await waitFor(() =>
      expect(create).toHaveBeenCalledWith({
        bank_id: 'bank-1',
        name: '新知识点',
        description: '说明',
        sort_order: 1,
        parent_id: 'kp-source',
      }),
    )
  })

  it('edits an active knowledge point with expected revision and excludes self and descendants from parent options', async () => {
    const source = mockKnowledgePoint({
      id: 'kp-source',
      name: 'Source',
      revision: 2,
    })
    const child = mockKnowledgePoint({
      id: 'kp-child',
      parent_id: 'kp-source',
      name: 'Child',
    })
    const target = mockKnowledgePoint({
      id: 'kp-target',
      name: 'Target',
      revision: 3,
    })
    const update = vi.fn().mockResolvedValue({ ...source, revision: 3 })
    const { queryClient } = renderPage(
      makeMockClient({
        questionBanks: { list: bankList() },
        knowledgePoints: {
          list: vi.fn().mockResolvedValue({
            items: [source, child, target],
            total: 3,
          }),
          update,
        },
      }),
    )
    const invalidateSpy = vi.spyOn(queryClient, 'invalidateQueries')
    expect(await screen.findByText('Source')).toBeInTheDocument()

    await userEvent.click(screen.getByRole('button', { name: '编辑 Source' }))
    const dialog = await screen.findByRole('dialog')
    expect(
      selectOptionValues(within(dialog).getByLabelText('上级知识点')),
    ).toEqual(['', 'kp-target'])
    const name = within(dialog).getByLabelText('名称')
    await userEvent.clear(name)
    await userEvent.type(name, '更新知识点')
    await userEvent.click(within(dialog).getByRole('button', { name: '保存' }))

    await waitFor(() =>
      expect(update).toHaveBeenCalledWith('kp-source', {
        expected_revision: 2,
        name: '更新知识点',
        description: null,
        sort_order: 0,
        parent_id: null,
      }),
    )
    await waitFor(() =>
      expect(invalidateSpy).toHaveBeenCalledWith({
        queryKey: ['questions'],
      }),
    )
  })

  it('excludes the source and descendants from merge targets and sends revisions', async () => {
    const source = mockKnowledgePoint({
      id: 'kp-source',
      name: 'Source',
      revision: 2,
    })
    const child = mockKnowledgePoint({
      id: 'kp-child',
      parent_id: 'kp-source',
      name: 'Child',
    })
    const target = mockKnowledgePoint({
      id: 'kp-target',
      name: 'Target',
      revision: 3,
    })
    const merge = vi.fn().mockResolvedValue(mockKnowledgePoint())
    const { queryClient } = renderPage(
      makeMockClient({
        questionBanks: { list: bankList() },
        knowledgePoints: {
          list: vi.fn().mockResolvedValue({
            items: [source, child, target],
            total: 3,
          }),
          merge,
        },
      }),
    )
    const invalidateSpy = vi.spyOn(queryClient, 'invalidateQueries')
    expect(await screen.findByText('Source')).toBeInTheDocument()

    await userEvent.click(screen.getByRole('button', { name: '合并 Source' }))
    const dialog = await screen.findByRole('dialog')
    expect(
      selectOptionValues(within(dialog).getByLabelText('目标知识点')),
    ).toEqual(['kp-target'])
    await userEvent.click(within(dialog).getByRole('button', { name: '合并' }))

    await waitFor(() =>
      expect(merge).toHaveBeenCalledWith('kp-source', {
        target_id: 'kp-target',
        source_expected_revision: 2,
        target_expected_revision: 3,
      }),
    )
    await waitFor(() =>
      expect(invalidateSpy).toHaveBeenCalledWith({
        queryKey: ['questions'],
      }),
    )
  })

  it('sends expected revision on delete and shows the server conflict message', async () => {
    const source = mockKnowledgePoint({
      id: 'kp-source',
      name: 'Source',
      revision: 2,
    })
    const remove = vi
      .fn()
      .mockRejectedValue(
        new AqbClientError('知识点已被题目引用，不能删除', {
          code: 40901,
          status: 409,
        }),
      )
    renderPage(
      makeMockClient({
        questionBanks: { list: bankList() },
        knowledgePoints: {
          list: vi.fn().mockResolvedValue({ items: [source], total: 1 }),
          delete: remove,
        },
      }),
    )
    expect(await screen.findByText('Source')).toBeInTheDocument()

    await userEvent.click(screen.getByRole('button', { name: '删除 Source' }))
    const dialog = await screen.findByRole('alertdialog')
    await userEvent.click(within(dialog).getByRole('button', { name: '删除' }))

    await waitFor(() => expect(remove).toHaveBeenCalledWith('kp-source', 2))
    expect(
      await within(dialog).findByText('知识点已被题目引用，不能删除'),
    ).toBeInTheDocument()
  })
})
