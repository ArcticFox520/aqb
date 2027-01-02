import { fireEvent, screen, waitFor } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import { AqbClientError } from '@/lib/api-contract'
import { renderWithClient } from '@/test/render'
import { makeMockClient, mockBackupView } from '@/test/mock-client'
import { BackupsPage } from '@/features/backups/backups-page'

const emptyPage = { items: [], total: 0, page: 1, page_size: 20 }

describe('BackupsPage', () => {
  it('lists backups, creates one and requires confirmation before restore', async () => {
    const backup = mockBackupView({ note: 'before upgrade' })
    const list = vi.fn(async () => ({ ...emptyPage, items: [backup], total: 1 }))
    const create = vi.fn(async () => mockBackupView({ id: 'backup-2', filename: 'second.zip' }))
    const restore = vi.fn(async () => ({
      backup_id: backup.id,
      pre_restore_backup_id: 'pre-1',
      restart_required: true,
      warnings: [],
    }))
    const client = makeMockClient({
      backups: {
        list: list as never,
        create: create as never,
        restore: restore as never,
        restoreStatus: vi.fn(async () => ({
          phase: 'none',
          backup_id: null,
          pre_restore_backup_id: null,
          restart_required: false,
          warnings: [],
          error: null,
        })) as never,
      },
    })
    renderWithClient(<BackupsPage />, client)
    expect(await screen.findByText(backup.filename)).toBeInTheDocument()
    fireEvent.change(screen.getByLabelText('备份备注（可选）'), {
      target: { value: 'manual note' },
    })
    fireEvent.click(screen.getByRole('button', { name: '创建备份' }))
    await waitFor(() =>
      expect(create).toHaveBeenCalledWith({ note: 'manual note' }),
    )

    fireEvent.click(screen.getByRole('button', { name: '恢复' }))
    expect(screen.getByText(/确认从该备份恢复/)).toBeInTheDocument()
    expect(restore).not.toHaveBeenCalled()
    fireEvent.click(screen.getByRole('button', { name: '确认恢复' }))
    await waitFor(() => expect(restore).toHaveBeenCalledWith(backup.id))
    expect(
      await screen.findByText(/请重启应用\/服务器以完成数据替换/),
    ).toBeInTheDocument()
    expect(screen.getByText(/pre_restore=pre-1/)).toBeInTheDocument()
  })

  it('downloads and deletes backups through the client', async () => {
    const backup = mockBackupView()
    const download = vi.fn(async () => ({
      filename: backup.filename,
      content_base64: null,
      saved: true,
    }))
    const remove = vi.fn(async () => ({ deleted: true }))
    const client = makeMockClient({
      backups: {
        list: vi.fn(async () => ({ ...emptyPage, items: [backup], total: 1 })) as never,
        download: download as never,
        delete: remove as never,
      },
    })
    renderWithClient(<BackupsPage />, client)
    fireEvent.click(await screen.findByRole('button', { name: '下载' }))
    await waitFor(() => expect(download).toHaveBeenCalledWith(backup.id))
    expect(
      await screen.findByText(/已保存到下载目录/),
    ).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: '删除' }))
    await waitFor(() => expect(remove).toHaveBeenCalledWith(backup.id))
  })

  it('shows AI key re-entry warning and rollback state', async () => {
    const client = makeMockClient({
      backups: {
        list: vi.fn(async () => emptyPage) as never,
        restoreStatus: vi.fn(async () => ({
          phase: 'rolled_back',
          backup_id: 'b1',
          pre_restore_backup_id: 'pre-1',
          restart_required: false,
          warnings: ['ai_keys_require_reentry'],
          error: 'staging failed',
        })) as never,
      },
    })
    renderWithClient(<BackupsPage />, client)
    expect(await screen.findByText(/恢复失败并已回滚/)).toBeInTheDocument()
    expect(screen.getByText(/重新录入 API Key/)).toBeInTheDocument()
    expect(screen.getByText(/staging failed/)).toBeInTheDocument()
  })
})


  it('maps maintenance write rejection to a clear message', async () => {
    const client = makeMockClient({
      backups: {
        list: vi.fn(async () => emptyPage) as never,
        create: vi.fn(async () => {
          throw new AqbClientError('maintenance', { code: 50302, status: 503 })
        }) as never,
      },
    })
    renderWithClient(<BackupsPage />, client)
    fireEvent.click(await screen.findByRole('button', { name: '创建备份' }))
    expect(
      await screen.findByText(/维护模式中：恢复待重启或正在执行/),
    ).toBeInTheDocument()
  })
