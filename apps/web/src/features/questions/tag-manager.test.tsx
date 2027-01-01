import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { makeMockClient, mockTag } from '@/test/mock-client'
import { renderWithClient } from '@/test/render'
import { QuestionTagManagerDialog } from './tag-manager-dialog'

function renderManager(client: ReturnType<typeof makeMockClient>) {
  return renderWithClient(
    <QuestionTagManagerDialog open onOpenChange={vi.fn()} />,
    client,
  )
}

describe('QuestionTagManagerDialog', () => {
  it('creates, renames and deletes tags with expected revisions', async () => {
    const tag = mockTag({ id: 'tag-1', name: 'Tag', revision: 2 })
    const create = vi.fn().mockResolvedValue(mockTag({ id: 'tag-2' }))
    const update = vi.fn().mockResolvedValue({ ...tag, revision: 3 })
    const remove = vi.fn().mockResolvedValue(undefined)
    renderManager(
      makeMockClient({
        tags: {
          list: vi.fn().mockResolvedValue({ items: [tag], total: 1 }),
          create,
          update,
          delete: remove,
        },
      }),
    )
    expect(await screen.findByText('Tag')).toBeInTheDocument()

    await userEvent.type(screen.getByLabelText('新标签名称'), '新标签')
    await userEvent.click(screen.getByRole('button', { name: '添加标签' }))
    await waitFor(() =>
      expect(create).toHaveBeenCalledWith({ name: '新标签' }),
    )

    await userEvent.click(
      screen.getByRole('button', { name: '重命名 Tag' }),
    )
    const renameInput = await screen.findByLabelText('标签名称')
    expect(renameInput).toHaveValue('Tag')
    await userEvent.clear(renameInput)
    await userEvent.type(renameInput, '重命名标签')
    await userEvent.click(screen.getByRole('button', { name: '保存' }))
    await waitFor(() =>
      expect(update).toHaveBeenCalledWith('tag-1', {
        expected_revision: 2,
        name: '重命名标签',
      }),
    )

    await userEvent.click(screen.getByRole('button', { name: '删除 Tag' }))
    const dialog = await screen.findByRole('alertdialog')
    expect(within(dialog).getByText(/软删除/)).toBeInTheDocument()
    expect(within(dialog).getByText(/历史/)).toBeInTheDocument()
    await userEvent.click(within(dialog).getByRole('button', { name: '删除' }))
    await waitFor(() => expect(remove).toHaveBeenCalledWith('tag-1', 2))
  })
})
