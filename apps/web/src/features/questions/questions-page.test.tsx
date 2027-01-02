import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { AqbClientError } from '@/lib/api-contract'
import type { QuestionFilter } from '@/lib/contracts/content'
import type { JobFilter } from '@/lib/contracts/jobs'
import {
  makeMockClient,
  mockCategory,
  mockExportFile,
  mockExportFileView,
  mockImportReport,
  mockJob,
  mockQuestion,
  mockQuestionBank,
  mockTag,
} from '@/test/mock-client'
import { renderWithClient } from '@/test/render'
import { QuestionsPage } from './questions-page'

const saveExportFileMock = vi.hoisted(() => vi.fn())

vi.mock('@/lib/download', () => ({
  saveExportFile: saveExportFileMock,
}))

const DEFAULT_FILTER: QuestionFilter = {
  include_subcategories: true,
  review_status: 'approved',
  status: 'active',
  include_deleted: false,
  sort: 'created_at',
  order: 'desc',
  page: 1,
  page_size: 20,
}

function renderPage(client: ReturnType<typeof makeMockClient>) {
  return renderWithClient(<QuestionsPage />, client)
}

function lastFilter(list: ReturnType<typeof vi.fn>): QuestionFilter {
  const calls = list.mock.calls
  return calls[calls.length - 1]?.[0] as QuestionFilter
}

beforeEach(() => {
  saveExportFileMock.mockReset()
})

describe('QuestionsPage', () => {
  it('requests the default filter and paginates on the server', async () => {
    const first = mockQuestion({ id: 'q-1', stem: 'First Question' })
    const second = mockQuestion({ id: 'q-2', stem: 'Second Question' })
    const list = vi.fn(async (filter?: QuestionFilter) =>
      filter?.page === 2
        ? { items: [second], total: 45, page: 2, page_size: 20 }
        : { items: [first], total: 45, page: 1, page_size: 20 },
    )
    renderPage(makeMockClient({ questions: { list } }))

    expect(await screen.findByText('First Question')).toBeInTheDocument()
    expect(list).toHaveBeenCalledWith(DEFAULT_FILTER)
    expect(screen.getByText('共 45 题')).toBeInTheDocument()
    expect(screen.getByText('第 1 / 3 页')).toBeInTheDocument()

    await userEvent.click(screen.getByRole('button', { name: '下一页' }))

    await waitFor(() =>
      expect(list).toHaveBeenCalledWith({
        ...DEFAULT_FILTER,
        page: 2,
      }),
    )
    expect(await screen.findByText('Second Question')).toBeInTheDocument()
    expect(screen.getByText('第 2 / 3 页')).toBeInTheDocument()
  })

  it('sends filter changes to the server', async () => {
    const list = vi.fn().mockResolvedValue({
      items: [],
      total: 0,
      page: 1,
      page_size: 20,
    })
    const categoriesList = vi
      .fn()
      .mockResolvedValue({ items: [mockCategory()], total: 1 })
    const banksList = vi
      .fn()
      .mockResolvedValue({ items: [mockQuestionBank()], total: 1 })
    const tagsList = vi
      .fn()
      .mockResolvedValue({ items: [mockTag()], total: 1 })
    renderPage(
      makeMockClient({
        questionBanks: { list: banksList },
        categories: { list: categoriesList },
        tags: { list: tagsList },
        questions: { list },
      }),
    )
    await screen.findByText('暂无题目')

    await userEvent.type(screen.getByLabelText('搜索'), 'matrix')
    await waitFor(() =>
      expect(lastFilter(list)).toMatchObject({ q: 'matrix', page: 1 }),
    )

    await userEvent.selectOptions(
      screen.getByLabelText('题型'),
      'single_choice',
    )
    await waitFor(() =>
      expect(lastFilter(list)).toMatchObject({
        q: 'matrix',
        type: 'single_choice',
        page: 1,
      }),
    )

    await userEvent.selectOptions(screen.getByLabelText('题库'), 'bank-1')
    await waitFor(() =>
      expect(lastFilter(list)).toMatchObject({
        q: 'matrix',
        type: 'single_choice',
        bank_id: 'bank-1',
        page: 1,
      }),
    )
    expect(
      await screen.findByRole('option', { name: 'Mock Category' }),
    ).toBeInTheDocument()

    await userEvent.selectOptions(
      screen.getByLabelText('分类'),
      'category-1',
    )
    await waitFor(() =>
      expect(lastFilter(list)).toMatchObject({
        bank_id: 'bank-1',
        category_id: 'category-1',
      }),
    )

    await userEvent.click(screen.getByLabelText('包含子分类'))
    await waitFor(() =>
      expect(lastFilter(list)).toMatchObject({
        include_subcategories: false,
      }),
    )

    await userEvent.selectOptions(
      screen.getByLabelText('审核状态'),
      'all',
    )
    await userEvent.selectOptions(screen.getByLabelText('题目状态'), 'all')
    await userEvent.click(screen.getByLabelText('包含已删除'))
    await waitFor(() =>
      expect(lastFilter(list)).toMatchObject({
        review_status: 'all',
        status: 'all',
        include_deleted: true,
      }),
    )
  })

  it('archives with expected revision and restores deleted rows', async () => {
    const active = mockQuestion({
      id: 'q-active',
      stem: 'Active Question',
      revision: 4,
    })
    const deleted = mockQuestion({
      id: 'q-deleted',
      stem: 'Deleted Question',
      revision: 7,
      status: 'archived',
      deleted_at: 123,
    })
    const list = vi.fn().mockResolvedValue({
      items: [active, deleted],
      total: 2,
      page: 1,
      page_size: 20,
    })
    const remove = vi.fn().mockResolvedValue(undefined)
    const restore = vi
      .fn()
      .mockResolvedValue({ ...deleted, deleted_at: null, status: 'active' })
    renderPage(
      makeMockClient({
        questions: { list, delete: remove, restore },
      }),
    )
    expect(await screen.findByText('Active Question')).toBeInTheDocument()
    expect(screen.getByText('Deleted Question')).toBeInTheDocument()
    expect(
      screen.getByRole('link', { name: 'Active Question' }),
    ).toHaveAttribute('href', '/questions/q-active')
    expect(
      screen.getByRole('link', { name: '编辑 Active Question' }),
    ).toHaveAttribute('href', '/questions/q-active/edit')

    await userEvent.click(
      screen.getByRole('button', { name: '归档 Active Question' }),
    )
    const dialog = await screen.findByRole('alertdialog')
    expect(within(dialog).getByText('归档题目')).toBeInTheDocument()
    await userEvent.click(within(dialog).getByRole('button', { name: '归档' }))
    await waitFor(() => expect(remove).toHaveBeenCalledWith('q-active', 4))

    await userEvent.click(
      screen.getByRole('button', { name: '恢复 Deleted Question' }),
    )
    await waitFor(() => expect(restore).toHaveBeenCalledWith('q-deleted', 7))
  })

  it('keeps pagination when the current page becomes empty after archiving', async () => {
    const first = mockQuestion({
      id: 'q-1',
      stem: 'First Page',
      revision: 1,
    })
    const second = mockQuestion({
      id: 'q-2',
      stem: 'Second Page',
      revision: 2,
    })
    let archived = false
    const list = vi.fn(async (filter?: QuestionFilter) => {
      if (archived) {
        return { items: [], total: 20, page: 2, page_size: 20 }
      }
      return filter?.page === 2
        ? { items: [second], total: 21, page: 2, page_size: 20 }
        : { items: [first], total: 21, page: 1, page_size: 20 }
    })
    const remove = vi.fn(async () => {
      archived = true
    })
    renderPage(
      makeMockClient({ questions: { list, delete: remove } }),
    )
    expect(await screen.findByText('First Page')).toBeInTheDocument()
    expect(screen.getByText('第 1 / 2 页')).toBeInTheDocument()

    await userEvent.click(screen.getByRole('button', { name: '下一页' }))
    expect(await screen.findByText('Second Page')).toBeInTheDocument()
    expect(screen.getByText('第 2 / 2 页')).toBeInTheDocument()

    await userEvent.click(
      screen.getByRole('button', { name: '归档 Second Page' }),
    )
    const dialog = await screen.findByRole('alertdialog')
    await userEvent.click(within(dialog).getByRole('button', { name: '归档' }))
    await waitFor(() => expect(remove).toHaveBeenCalledWith('q-2', 2))

    await waitFor(() => expect(screen.getByText('共 20 题')).toBeInTheDocument())
    expect(screen.queryByText('暂无题目')).not.toBeInTheDocument()
    expect(screen.getByRole('button', { name: '上一页' })).toBeEnabled()
  })

  it('imports a file, shows row errors, and refreshes the list', async () => {
    const list = vi.fn().mockResolvedValue({
      items: [mockQuestion()],
      total: 1,
      page: 1,
      page_size: 20,
    })
    const importQuestions = vi.fn().mockResolvedValue(
      mockImportReport({
        imported: 1,
        failed: 1,
        errors: [{ row: 2, message: '答案无效' }],
      }),
    )
    const tagsList = vi.fn().mockResolvedValue({ items: [], total: 0 })
    renderPage(
      makeMockClient({
        questionBanks: {
          list: vi
            .fn()
            .mockResolvedValue({ items: [mockQuestionBank()], total: 1 }),
        },
        tags: { list: tagsList },
        questions: { list, import: importQuestions },
      }),
    )
    expect(await screen.findByText('Mock Question')).toBeInTheDocument()
    await waitFor(() => expect(tagsList).toHaveBeenCalled())
    const initialTagCalls = tagsList.mock.calls.length
    const initialListCalls = list.mock.calls.length

    await userEvent.click(screen.getByRole('button', { name: '导入' }))
    const dialog = await screen.findByRole('dialog')
    expect(within(dialog).getByLabelText('目标题库')).toHaveValue('bank-1')
    const file = new File(['[]'], 'questions.json', {
      type: 'application/json',
    })
    await userEvent.upload(within(dialog).getByLabelText('文件'), file)
    await userEvent.click(within(dialog).getByRole('button', { name: '导入' }))

    await waitFor(() =>
      expect(importQuestions).toHaveBeenCalledWith({
        bank_id: 'bank-1',
        filename: 'questions.json',
        content_base64: 'W10=',
      }),
    )
    expect(
      await within(dialog).findByText('成功 1 题，失败 1 行'),
    ).toBeInTheDocument()
    expect(within(dialog).getByText('第 2 行：答案无效')).toBeInTheDocument()
    await waitFor(() =>
      expect(list.mock.calls.length).toBeGreaterThan(initialListCalls),
    )
    await waitFor(() =>
      expect(tagsList.mock.calls.length).toBeGreaterThan(initialTagCalls),
    )
  })

  it('does not show an import report when the server rejects the file', async () => {
    const importQuestions = vi
      .fn()
      .mockRejectedValue(
        new AqbClientError('导入文件不是有效 JSON', {
          code: 42200,
          status: 422,
        }),
      )
    renderPage(
      makeMockClient({
        questionBanks: {
          list: vi
            .fn()
            .mockResolvedValue({ items: [mockQuestionBank()], total: 1 }),
        },
        questions: { import: importQuestions },
      }),
    )
    await screen.findByText('暂无题目')

    await userEvent.click(screen.getByRole('button', { name: '导入' }))
    const dialog = await screen.findByRole('dialog')
    const file = new File(['not-json'], 'questions.json', {
      type: 'application/json',
    })
    await userEvent.upload(within(dialog).getByLabelText('文件'), file)
    await userEvent.click(within(dialog).getByRole('button', { name: '导入' }))

    expect(
      await within(dialog).findByText('导入文件不是有效 JSON'),
    ).toBeInTheDocument()
    expect(within(dialog).queryByText(/成功 \d+ 题/)).not.toBeInTheDocument()
  })

  it('exports the current filter and saves the returned file for each format', async () => {
    saveExportFileMock.mockResolvedValue({
      filename: 'questions-export-1.json',
    })
    const exported = mockExportFile({
      filename: 'questions-export-1.json',
      content_base64: 'W10=',
    })
    const exportQuestions = vi.fn().mockResolvedValue(exported)
    renderPage(
      makeMockClient({
        questions: {
          list: vi.fn().mockResolvedValue({
            items: [],
            total: 0,
            page: 1,
            page_size: 20,
          }),
          export: exportQuestions,
        },
      }),
    )
    await screen.findByText('暂无题目')

    await userEvent.click(screen.getByRole('button', { name: '导出' }))
    await waitFor(() =>
      expect(exportQuestions).toHaveBeenCalledWith({
        format: 'json',
        filter: DEFAULT_FILTER,
      }),
    )
    expect(saveExportFileMock).toHaveBeenCalledWith(exported)
    expect(
      await screen.findByText('已导出：questions-export-1.json'),
    ).toBeInTheDocument()

    await userEvent.selectOptions(screen.getByLabelText('导出格式'), 'xlsx')
    await userEvent.click(screen.getByRole('button', { name: '导出' }))
    await waitFor(() =>
      expect(exportQuestions).toHaveBeenLastCalledWith({
        format: 'xlsx',
        filter: DEFAULT_FILTER,
      }),
    )
  })
  it('submits a background import job and reports its result from the job', async () => {
    const bank = mockQuestionBank({ id: 'bank-1', name: 'Import Bank' })
    const importAsync = vi.fn(async () =>
      mockJob({ id: 'job-import', kind: 'question_import', status: 'pending' }),
    )
    const jobsGet = vi.fn(async () =>
      mockJob({
        id: 'job-import',
        kind: 'question_import',
        status: 'succeeded',
        progress: 100,
        result: { imported: 1, failed: 0, errors: [] },
      }),
    )
    renderPage(
      makeMockClient({
        questionBanks: {
          list: vi.fn(async () => ({ items: [bank], total: 1 })),
        },
        questions: {
          list: vi.fn(async () => ({
            items: [],
            total: 0,
            page: 1,
            page_size: 20,
          })),
          importAsync,
        },
        jobs: { get: jobsGet },
      }),
    )
    await screen.findByText('暂无题目')
    await userEvent.click(screen.getByRole('button', { name: '后台导入' }))
    const dialog = await screen.findByRole('dialog')
    await userEvent.selectOptions(
      within(dialog).getByLabelText('目标题库'),
      bank.id,
    )
    const file = new File(['[]'], 'async.json', {
      type: 'application/json',
    })
    await userEvent.upload(within(dialog).getByLabelText('文件'), file)
    await userEvent.click(
      within(dialog).getByRole('button', { name: '开始导入任务' }),
    )

    await waitFor(() =>
      expect(importAsync).toHaveBeenCalledWith({
        bank_id: bank.id,
        filename: 'async.json',
        content_base64: 'W10=',
      }),
    )
    expect(await within(dialog).findByText('成功 1 题，失败 0 行')).toBeInTheDocument()
    await waitFor(() => expect(jobsGet).toHaveBeenCalledWith('job-import'))
  })

  it('creates a background export job and downloads or deletes export files', async () => {
    const exportAsync = vi.fn(async () =>
      mockJob({ id: 'job-export', kind: 'question_export', status: 'pending' }),
    )
    const exportView = mockExportFileView({
      id: 'export-1',
      filename: 'questions-export-1.json',
    })
    const exportList = vi.fn(async () => ({
      items: [exportView],
      total: 1,
      page: 1,
      page_size: 50,
    }))
    const download = vi.fn(async () =>
      mockExportFile({ filename: exportView.filename, content_base64: 'W10=' }),
    )
    const remove = vi.fn(async () => ({ deleted: true }))
    saveExportFileMock.mockResolvedValue({ filename: exportView.filename })
    renderPage(
      makeMockClient({
        questions: {
          list: vi.fn(async () => ({
            items: [],
            total: 0,
            page: 1,
            page_size: 20,
          })),
          exportAsync,
        },
        exports: {
          list: exportList,
          download,
          delete: remove,
        },
      }),
    )
    await screen.findByText('暂无题目')
    await userEvent.click(screen.getByRole('button', { name: '后台导出' }))
    await waitFor(() =>
      expect(exportAsync).toHaveBeenCalledWith({
        format: 'json',
        filter: DEFAULT_FILTER,
      }),
    )
    expect(await screen.findByText(exportView.filename)).toBeInTheDocument()
    await userEvent.click(
      screen.getByRole('button', {
        name: `下载导出文件 ${exportView.filename}`,
      }),
    )
    await waitFor(() => expect(download).toHaveBeenCalledWith(exportView.id))
    expect(saveExportFileMock).toHaveBeenCalledWith(
      expect.objectContaining({ filename: exportView.filename }),
    )
    expect(
      await screen.findByText(`已下载：${exportView.filename}`),
    ).toBeInTheDocument()

    await userEvent.click(
      screen.getByRole('button', {
        name: `删除导出文件 ${exportView.filename}`,
      }),
    )
    await waitFor(() => expect(remove).toHaveBeenCalledWith(exportView.id))
  })

  it('shows transfer progress, failure details and allows cancellation', async () => {
    const running = mockJob({
      id: 'job-import',
      kind: 'question_import',
      status: 'running',
      progress: 40,
    })
    const failed = mockJob({
      id: 'job-export',
      kind: 'question_export',
      status: 'failed',
      progress: 30,
      error_code: 'export_write_failed',
      error_message: '写入导出文件失败',
    })
    const list = vi.fn(async (filter?: JobFilter) =>
      filter?.kind === 'question_import'
        ? { items: [running], total: 1, page: 1, page_size: 10 }
        : { items: [failed], total: 1, page: 1, page_size: 10 },
    )
    const cancel = vi.fn(async () =>
      mockJob({ id: 'job-import', kind: 'question_import', status: 'cancelled' }),
    )
    renderPage(
      makeMockClient({
        questions: {
          list: vi.fn(async () => ({
            items: [],
            total: 0,
            page: 1,
            page_size: 20,
          })),
        },
        jobs: { list, cancel },
      }),
    )
    await screen.findByText('暂无题目')
    expect(
      await screen.findByRole('progressbar', {
        name: '传输任务 job-import 进度',
      }),
    ).toHaveAttribute('aria-valuenow', '40')
    expect(
      await screen.findByText('export_write_failed：写入导出文件失败'),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('button', { name: '重试导出' }),
    ).toBeInTheDocument()
    await userEvent.click(
      screen.getByRole('button', { name: '取消传输任务 job-import' }),
    )
    await waitFor(() => expect(cancel).toHaveBeenCalledWith('job-import'))
  })

})
