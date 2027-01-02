import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { AqbClientError } from '@/lib/api-contract'
import type { JobFilter } from '@/lib/contracts/jobs'
import {
  makeMockClient,
  mockJob,
  mockJobLog,
} from '@/test/mock-client'
import { renderWithClient } from '@/test/render'
import { JobsPage } from './jobs-page'

function renderJobs(client: ReturnType<typeof makeMockClient>) {
  return renderWithClient(<JobsPage />, client)
}

function lastJobFilter(list: ReturnType<typeof vi.fn>): JobFilter {
  const calls = list.mock.calls
  return calls[calls.length - 1]?.[0] as JobFilter
}

describe('JobsPage', () => {
  it('loads jobs, shows progress, relation and a terminal cancel state', async () => {
    const running = mockJob({
      id: 'job-1',
      kind: 'question_generation',
      status: 'running',
      progress: 50,
      attempt: 1,
      max_attempts: 3,
      related_entity_type: 'generation',
      related_entity_id: 'generation-1',
    })
    const list = vi.fn(async (_filter?: JobFilter) => {
      void _filter
      return {
        items: [running],
        total: 45,
        page: 1,
        page_size: 20,
      }
    })
    renderJobs(makeMockClient({ jobs: { list } }))

    expect(await screen.findByText('job-1')).toBeInTheDocument()
    expect(list).toHaveBeenCalledWith({ page: 1, page_size: 20 })
    const table = screen.getByRole('table')
    expect(within(table).getByText('题目生成')).toBeInTheDocument()
    expect(within(table).getByText('运行中')).toBeInTheDocument()
    expect(
      within(table).getByRole('progressbar', {
        name: '任务 job-1 进度',
      }),
    ).toHaveAttribute('aria-valuenow', '50')
    expect(within(table).getByText('1/3')).toBeInTheDocument()
    expect(within(table).getByText('生成记录')).toBeInTheDocument()
    expect(within(table).getByText('generation-1')).toBeInTheDocument()
    expect(screen.getByText('共 45 个任务')).toBeInTheDocument()
    expect(screen.getByText('第 1 / 3 页')).toBeInTheDocument()
    expect(
      screen.getByRole('button', { name: '取消任务 job-1' }),
    ).toBeInTheDocument()

    const terminal = mockJob({
      id: 'job-terminal',
      status: 'succeeded',
      progress: 100,
    })
    list.mockResolvedValue({
      items: [terminal],
      total: 1,
      page: 1,
      page_size: 20,
    })
    await userEvent.click(screen.getByRole('button', { name: '下一页' }))
    await waitFor(() =>
      expect(lastJobFilter(list)).toEqual({ page: 2, page_size: 20 }),
    )
    expect(await screen.findByText('job-terminal')).toBeInTheDocument()
    expect(
      screen.queryByRole('button', { name: '取消任务 job-terminal' }),
    ).not.toBeInTheDocument()
  })

  it('sends kind, status, relation and page-size filters with page reset', async () => {
    const job = mockJob({ id: 'job-1' })
    const list = vi.fn(async (_filter?: JobFilter) => {
      void _filter
      return { items: [job], total: 45, page: 1, page_size: 20 }
    })
    renderJobs(makeMockClient({ jobs: { list } }))
    await screen.findByText('job-1')

    await userEvent.click(screen.getByRole('button', { name: '下一页' }))
    await waitFor(() =>
      expect(lastJobFilter(list)).toEqual({ page: 2, page_size: 20 }),
    )
    await userEvent.selectOptions(
      screen.getByLabelText('任务类型'),
      'question_generation',
    )
    await waitFor(() =>
      expect(lastJobFilter(list)).toMatchObject({
        kind: 'question_generation',
        page: 1,
      }),
    )
    await userEvent.selectOptions(screen.getByLabelText('状态'), 'failed')
    await waitFor(() =>
      expect(lastJobFilter(list)).toMatchObject({
        status: 'failed',
        page: 1,
      }),
    )
    await userEvent.selectOptions(
      screen.getByLabelText('关联类型'),
      'generation',
    )
    await waitFor(() =>
      expect(lastJobFilter(list)).toMatchObject({
        related_entity_type: 'generation',
        page: 1,
      }),
    )
    await userEvent.type(
      screen.getByLabelText('关联实体 ID'),
      'generation-9',
    )
    await waitFor(() =>
      expect(lastJobFilter(list)).toMatchObject({
        related_entity_id: 'generation-9',
        page: 1,
      }),
    )
    await userEvent.selectOptions(
      screen.getByLabelText('每页条数'),
      '50',
    )
    await waitFor(() =>
      expect(lastJobFilter(list)).toMatchObject({
        page: 1,
        page_size: 50,
      }),
    )
  })

  it('shows the empty state and retries a failed list request', async () => {
    const empty = renderJobs(makeMockClient())
    expect(await screen.findByText('暂无任务')).toBeInTheDocument()
    empty.unmount()

    const list = vi.fn().mockRejectedValue(new Error('任务列表不可用'))
    renderJobs(makeMockClient({ jobs: { list } }))
    expect(await screen.findByText('任务列表不可用')).toBeInTheDocument()
    const calls = list.mock.calls.length
    await userEvent.click(screen.getByRole('button', { name: '重试' }))
    await waitFor(() => expect(list.mock.calls.length).toBe(calls + 1))
  })

  it('requests cancellation and shows the in-progress cancel state', async () => {
    const job = mockJob({
      id: 'job-1',
      status: 'running',
      progress: 30,
      cancel_requested: false,
    })
    let requested = false
    const list = vi.fn(async (_filter?: JobFilter) => {
      void _filter
      return {
        items: [{ ...job, cancel_requested: requested }],
        total: 1,
        page: 1,
        page_size: 20,
      }
    })
    const cancel = vi.fn(async (_id: string) => {
      void _id
      requested = true
      return mockJob({
        id: 'job-1',
        status: 'running',
        cancel_requested: true,
      })
    })
    renderJobs(makeMockClient({ jobs: { list, cancel } }))
    await screen.findByText('job-1')

    await userEvent.click(
      screen.getByRole('button', { name: '取消任务 job-1' }),
    )
    await waitFor(() => expect(cancel).toHaveBeenCalledWith('job-1'))
    await waitFor(() =>
      expect(list.mock.calls.length).toBeGreaterThanOrEqual(2),
    )
    expect(await screen.findByText('取消中…')).toBeInTheDocument()
    expect(
      screen.queryByRole('button', { name: '取消任务 job-1' }),
    ).not.toBeInTheDocument()
  })

  it('shows cancel failures', async () => {
    const job = mockJob({ id: 'job-1', status: 'pending' })
    renderJobs(
      makeMockClient({
        jobs: {
          list: vi.fn(async () => ({
            items: [job],
            total: 1,
            page: 1,
            page_size: 20,
          })),
          cancel: vi
            .fn()
            .mockRejectedValue(
              new AqbClientError('任务不存在', {
                code: 40401,
                status: 404,
              }),
            ),
        },
      }),
    )
    await screen.findByText('job-1')
    await userEvent.click(
      screen.getByRole('button', { name: '取消任务 job-1' }),
    )
    expect(await screen.findByText('任务不存在')).toBeInTheDocument()
  })

  it('maps maintenance cancellation failures to a clear message', async () => {
    const job = mockJob({ id: 'job-1', status: 'pending' })
    renderJobs(
      makeMockClient({
        jobs: {
          list: vi.fn(async () => ({
            items: [job],
            total: 1,
            page: 1,
            page_size: 20,
          })),
          cancel: vi
            .fn()
            .mockRejectedValue(
              new AqbClientError('maintenance', {
                code: 50302,
                status: 503,
              }),
            ),
        },
      }),
    )
    await screen.findByText('job-1')
    await userEvent.click(
      screen.getByRole('button', { name: '取消任务 job-1' }),
    )
    expect(
      await screen.findByText(/维护模式中：恢复待重启或正在执行/),
    ).toBeInTheDocument()
  })

  it('opens a detail dialog with safe result summary and logs only', async () => {
    const job = mockJob({
      id: 'job-1',
      kind: 'question_generation',
      status: 'succeeded',
      progress: 100,
      related_entity_type: 'generation',
      related_entity_id: 'generation-1',
      result: {
        requested: 10,
        generated: 3,
        skipped: [{ index: 0, reason: '重复' }],
        errors: [{ message: '错误' }],
        points: [{ name: 'Point' }],
        counts: {
          total: 3,
          pending_review: 3,
          approved: 0,
          rejected: 0,
        },
        payload: 'SECRET_PAYLOAD',
        stored_path: '/secret/path',
      },
    })
    const logs = vi.fn(async (_id: string, _page: number, _size: number) => {
      void _id
      void _page
      void _size
      return {
        items: [
          mockJobLog({
            id: 'log-1',
            level: 'info',
            message: '安全日志消息',
            details: {
              payload: 'SECRET_DETAIL',
              path: '/hidden/path',
            },
          }),
        ],
        total: 25,
        page: 1,
        page_size: 20,
      }
    })
    renderJobs(
      makeMockClient({
        jobs: {
          list: vi.fn(async () => ({
            items: [job],
            total: 1,
            page: 1,
            page_size: 20,
          })),
          get: vi.fn(async () => job),
          logs,
        },
      }),
    )
    await screen.findByText('job-1')
    await userEvent.click(
      screen.getByRole('button', { name: '查看任务 job-1' }),
    )
    const dialog = await screen.findByRole('dialog')
    expect(within(dialog).getByText('任务详情')).toBeInTheDocument()
    expect(within(dialog).getByText('题目生成')).toBeInTheDocument()
    expect(within(dialog).getByText('已完成')).toBeInTheDocument()
    expect(await within(dialog).findByText('结果摘要')).toBeInTheDocument()
    const summary = within(dialog).getByRole('region', {
      name: '结果摘要',
    })
    function summaryValue(label: string): string | null {
      const labelNode = within(summary).getByText(label)
      return labelNode.parentElement?.querySelector('dd')?.textContent ?? null
    }
    expect(summaryValue('请求数量')).toBe('10')
    expect(summaryValue('生成数量')).toBe('3')
    expect(summaryValue('结果总数')).toBe('3')
    expect(summaryValue('待审核')).toBe('3')
    expect(summaryValue('跳过数量')).toBe('1')
    expect(summaryValue('错误数量')).toBe('1')
    expect(summaryValue('知识点数量')).toBe('1')
    expect(
      await within(dialog).findByText('安全日志消息'),
    ).toBeInTheDocument()
    expect(within(dialog).getByText('信息')).toBeInTheDocument()
    expect(within(dialog).getByText('共 25 条')).toBeInTheDocument()
    expect(
      within(dialog).getByText('第 1 / 2 页'),
    ).toBeInTheDocument()
    expect(document.body.textContent).not.toContain('SECRET_PAYLOAD')
    expect(document.body.textContent).not.toContain('SECRET_DETAIL')
    expect(document.body.textContent).not.toContain('/secret/path')
    expect(document.body.textContent).not.toContain('/hidden/path')

    await userEvent.click(
      within(dialog).getByRole('button', { name: '下一页' }),
    )
    await waitFor(() => expect(logs).toHaveBeenCalledWith('job-1', 2, 20))
    await userEvent.click(
      within(dialog).getByRole('button', { name: '关闭' }),
    )
    await waitFor(() =>
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument(),
    )
  })

  it('polls an active job list and stops after a terminal state', async () => {
    const pending = mockJob({
      id: 'job-1',
      status: 'pending',
      progress: 10,
    })
    const succeeded = mockJob({
      id: 'job-1',
      status: 'succeeded',
      progress: 100,
    })
    const list = vi
      .fn()
      .mockResolvedValueOnce({
        items: [pending],
        total: 1,
        page: 1,
        page_size: 20,
      })
      .mockResolvedValueOnce({
        items: [succeeded],
        total: 1,
        page: 1,
        page_size: 20,
      })
    renderJobs(makeMockClient({ jobs: { list } }))
    const progress = await screen.findByRole('progressbar', {
      name: '任务 job-1 进度',
    })
    expect(progress).toHaveAttribute('aria-valuenow', '10')
    await waitFor(
      () =>
        expect(
          screen.getByRole('progressbar', {
            name: '任务 job-1 进度',
          }),
        ).toHaveAttribute('aria-valuenow', '100'),
      { timeout: 5_000 },
    )
    expect(list).toHaveBeenCalledTimes(2)
    await new Promise((resolve) => setTimeout(resolve, 2_300))
    expect(list).toHaveBeenCalledTimes(2)
  }, 10_000)
})
