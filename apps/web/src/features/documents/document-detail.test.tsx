import { Route, Routes } from 'react-router-dom'
import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { AqbClientError } from '@/lib/api-contract'
import {
  makeMockClient,
  mockDocument,
  mockDocumentCapabilities,
  mockDocumentPage,
  mockDocumentPageDetail,
  mockJob,
  mockQuestionBank,
} from '@/test/mock-client'
import { renderWithClient } from '@/test/render'
import { DocumentDetailPage } from './document-detail-page'

function renderDetail(
  client: ReturnType<typeof makeMockClient>,
  path = '/documents/document-1',
) {
  return renderWithClient(
    <Routes>
      <Route path="/documents" element={<div>资料列表页面</div>} />
      <Route path="/documents/:id" element={<DocumentDetailPage />} />
      <Route path="/generate" element={<div>生成页面</div>} />
    </Routes>,
    client,
    { initialEntries: [path] },
  )
}

function resolvedCapabilities() {
  return mockDocumentCapabilities({
    poppler: { available: true, version: '24.01', message: null },
    tesseract: { available: true, version: '5.3', message: null },
    ocr_languages: ['eng', 'chi_sim'],
  })
}

describe('DocumentDetailPage', () => {
  it('loads metadata, pages, capabilities, job progress, text and image', async () => {
    const bank = mockQuestionBank({ id: 'bank-1', name: '高数题库' })
    const document = mockDocument({
      id: 'document-1',
      bank_id: 'bank-1',
      title: '线性代数讲义',
      status: 'parsed',
      parsed_page_count: 1,
      page_count: 1,
      latest_job_id: 'job-1',
    })
    const listPages = vi.fn(async () => ({
      items: [
        mockDocumentPage({
          page_no: 1,
          extraction_method: 'ocr',
          has_image: true,
          char_count: 6,
        }),
      ],
      total: 1,
      page: 1,
      page_size: 20,
    }))
    const getPage = vi.fn(async () =>
      mockDocumentPageDetail({
        page_no: 1,
        text: '第一页正文',
        image_base64: 'aGVsbG8=',
        image_mime_type: 'image/png',
      }),
    )
    const jobsGet = vi.fn(async () =>
      mockJob({ status: 'succeeded', progress: 100 }),
    )
    renderDetail(
      makeMockClient({
        documents: {
          get: vi.fn(async () => document),
          listPages,
          getPage,
          capabilities: vi.fn(async () => resolvedCapabilities()),
        },
        questionBanks: {
          list: vi.fn(async () => ({ items: [bank], total: 1 })),
        },
        jobs: { get: jobsGet },
      }),
    )

    expect(
      await screen.findByRole('heading', { level: 1, name: '资料详情' }),
    ).toBeInTheDocument()
    expect(await screen.findByText('线性代数讲义')).toBeInTheDocument()
    expect(screen.getByText('已解析')).toBeInTheDocument()
    expect(screen.getByText('高数题库')).toBeInTheDocument()
    expect(screen.getByText('原始文件')).toBeInTheDocument()
    expect(screen.getByText('Poppler：可用')).toBeInTheDocument()
    expect(screen.getByText('Tesseract：可用')).toBeInTheDocument()
    expect(screen.getByText('OCR 语言：eng, chi_sim')).toBeInTheDocument()
    expect(await screen.findByText(/进度 100%/)).toBeInTheDocument()

    expect(listPages).toHaveBeenCalledWith('document-1', 1, 20)
    expect(await screen.findByText('第一页正文')).toBeInTheDocument()
    expect(getPage).toHaveBeenCalledWith('document-1', 1)
    const image = screen.getByAltText('第 1 页图片')
    expect(image).toHaveAttribute(
      'src',
      'data:image/png;base64,aGVsbG8=',
    )
    expect(
      screen.getByRole('link', { name: '提取知识点' }),
    ).toHaveAttribute(
      'href',
      '/generate?document_id=document-1&mode=extraction',
    )
    expect(
      screen.getByRole('link', { name: '生成题目' }),
    ).toHaveAttribute('href', '/generate?document_id=document-1')
  })

  it('shows placeholders when a page has no text or image', async () => {
    renderDetail(
      makeMockClient({
        documents: {
          get: vi.fn(async () =>
            mockDocument({ id: 'document-1', latest_job_id: null }),
          ),
          listPages: vi.fn(async () => ({
            items: [mockDocumentPage({ page_no: 1, has_image: false })],
            total: 1,
            page: 1,
            page_size: 20,
          })),
          getPage: vi.fn(async () =>
            mockDocumentPageDetail({
              page_no: 1,
              text: null,
              image_base64: null,
            }),
          ),
        },
      }),
    )

    expect(await screen.findByText('该页没有文本')).toBeInTheDocument()
    expect(screen.getByText('该页没有图片')).toBeInTheDocument()
    expect(
      screen.getByText('尚未触发解析或 OCR 任务'),
    ).toBeInTheDocument()
  })

  it('shows a failed document error message', async () => {
    renderDetail(
      makeMockClient({
        documents: {
          get: vi.fn(async () =>
            mockDocument({
              id: 'document-1',
              status: 'failed',
              error_message: 'Poppler 未安装',
              latest_job_id: null,
            }),
          ),
        },
      }),
    )

    expect(await screen.findByText('失败')).toBeInTheDocument()
    expect(screen.getByRole('alert')).toHaveTextContent('Poppler 未安装')
  })

  it('triggers parse, force OCR and OCR with the expected requests', async () => {
    const parse = vi.fn(async () => ({ job_id: 'job-1' }))
    const ocr = vi.fn(async () => ({ job_id: 'job-1' }))
    renderDetail(
      makeMockClient({
        documents: {
          get: vi.fn(async () =>
            mockDocument({ id: 'document-1', latest_job_id: null }),
          ),
          parse,
          ocr,
        },
      }),
    )
    await screen.findByText('Mock Document')

    await userEvent.click(screen.getByRole('button', { name: '解析' }))
    await waitFor(() =>
      expect(parse).toHaveBeenCalledWith('document-1', {}),
    )
    await waitFor(() =>
      expect(
        screen.getByRole('button', { name: '强制 OCR' }),
      ).toBeEnabled(),
    )

    await userEvent.click(screen.getByRole('button', { name: '强制 OCR' }))
    await waitFor(() =>
      expect(parse).toHaveBeenCalledWith('document-1', {
        force_ocr: true,
      }),
    )
    await waitFor(() =>
      expect(
        screen.getByRole('button', { name: '重新 OCR' }),
      ).toBeEnabled(),
    )

    await userEvent.click(screen.getByRole('button', { name: '重新 OCR' }))
    await waitFor(() =>
      expect(ocr).toHaveBeenCalledWith('document-1', {}),
    )
  })

  it('shows 409 and 422 action errors without leaving the page', async () => {
    const parse = vi
      .fn()
      .mockRejectedValue(
        new AqbClientError('已有解析任务在运行', {
          code: 40905,
          status: 409,
        }),
      )
    const ocr = vi
      .fn()
      .mockRejectedValue(
        new AqbClientError('OCR 服务不可用', {
          code: 42202,
          status: 422,
        }),
      )
    renderDetail(
      makeMockClient({
        documents: {
          get: vi.fn(async () =>
            mockDocument({ id: 'document-1', latest_job_id: null }),
          ),
          parse,
          ocr,
        },
      }),
    )
    await screen.findByText('Mock Document')

    await userEvent.click(screen.getByRole('button', { name: '解析' }))
    expect(
      await screen.findByText('已有解析任务在运行'),
    ).toBeInTheDocument()

    await userEvent.click(screen.getByRole('button', { name: '重新 OCR' }))
    expect(
      await screen.findByText('OCR 服务不可用'),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', { level: 1, name: '资料详情' }),
    ).toBeInTheDocument()
  })

  it('shows 404 when the document cannot be loaded', async () => {
    renderDetail(
      makeMockClient({
        documents: {
          get: vi
            .fn()
            .mockRejectedValue(
              new AqbClientError('资料不存在', {
                code: 40401,
                status: 404,
              }),
            ),
        },
      }),
    )

    expect(await screen.findByText('资料不存在')).toBeInTheDocument()
    expect(screen.getByRole('alert')).toHaveTextContent('加载失败')
  })

  it('confirms deletion, calls the delete API and navigates to the list', async () => {
    const remove = vi.fn(async () => {})
    renderDetail(
      makeMockClient({
        documents: {
          get: vi.fn(async () =>
            mockDocument({ id: 'document-1', title: '待删除资料' }),
          ),
          delete: remove,
        },
      }),
    )
    await screen.findByText('待删除资料')

    await userEvent.click(screen.getByRole('button', { name: '删除' }))
    const dialog = await screen.findByRole('alertdialog')
    expect(within(dialog).getByText(/待删除资料/)).toBeInTheDocument()
    await userEvent.click(within(dialog).getByRole('button', { name: '删除' }))

    await waitFor(() => expect(remove).toHaveBeenCalledWith('document-1'))
    expect(await screen.findByText('资料列表页面')).toBeInTheDocument()
  })

  it('polls an active job and stops after it reaches a terminal state', async () => {
    const jobsGet = vi
      .fn()
      .mockResolvedValueOnce(
        mockJob({ status: 'running', progress: 50 }),
      )
      .mockResolvedValueOnce(
        mockJob({ status: 'succeeded', progress: 100 }),
      )
    renderDetail(
      makeMockClient({
        documents: {
          get: vi.fn(async () =>
            mockDocument({ id: 'document-1', latest_job_id: 'job-1' }),
          ),
        },
        jobs: { get: jobsGet },
      }),
      '/documents/document-1',
    )

    expect(await screen.findByText(/进度 50%/)).toBeInTheDocument()
    expect(
      await screen.findByText(/进度 100%/, {}, { timeout: 5_000 }),
    ).toBeInTheDocument()
    expect(jobsGet).toHaveBeenCalledTimes(2)

    await new Promise((resolve) => setTimeout(resolve, 2_300))
    expect(jobsGet).toHaveBeenCalledTimes(2)
  }, 10_000)

  it('refreshes document and pages when the watched job reaches a terminal state', async () => {
    const jobsGet = vi
      .fn()
      .mockResolvedValueOnce(
        mockJob({ id: 'job-1', status: 'running', progress: 50 }),
      )
      .mockResolvedValueOnce(
        mockJob({ id: 'job-1', status: 'succeeded', progress: 100 }),
      )
    const documentsGet = vi
      .fn()
      .mockResolvedValueOnce(
        mockDocument({
          id: 'document-1',
          status: 'queued',
          page_count: 0,
          parsed_page_count: 0,
          latest_job_id: 'job-1',
        }),
      )
      .mockResolvedValueOnce(
        mockDocument({
          id: 'document-1',
          status: 'parsed',
          page_count: 1,
          parsed_page_count: 1,
          latest_job_id: 'job-1',
        }),
      )
    const listPages = vi
      .fn()
      .mockResolvedValueOnce({
        items: [],
        total: 0,
        page: 1,
        page_size: 20,
      })
      .mockResolvedValueOnce({
        items: [mockDocumentPage({ page_no: 1 })],
        total: 1,
        page: 1,
        page_size: 20,
      })
    renderDetail(
      makeMockClient({
        documents: {
          get: documentsGet,
          listPages,
          getPage: vi.fn(async () => mockDocumentPageDetail()),
        },
        jobs: { get: jobsGet },
      }),
      '/documents/document-1',
    )

    expect(await screen.findByText(/进度 50%/)).toBeInTheDocument()
    expect(await screen.findByText('暂无页面')).toBeInTheDocument()
    expect(
      await screen.findByText(/进度 100%/, {}, { timeout: 5_000 }),
    ).toBeInTheDocument()
    await waitFor(() =>
      expect(documentsGet.mock.calls.length).toBeGreaterThanOrEqual(2),
    )
    await waitFor(() =>
      expect(listPages.mock.calls.length).toBeGreaterThanOrEqual(2),
    )
    expect(await screen.findByText('已解析')).toBeInTheDocument()
    expect(
      await screen.findByRole('button', { name: '查看第 1 页' }),
    ).toBeInTheDocument()
  }, 10_000)
})
