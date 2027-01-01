import { useState } from 'react'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { QueryState } from '@/components/query-state'
import type { DocumentPage } from '@/lib/contracts/documents'
import { useDocumentPage, useDocumentPages } from './content-hooks'
import {
  DOCUMENT_PAGE_STATUS_LABELS,
  EXTRACTION_METHOD_LABELS,
} from './labels'

const EMPTY_PAGES: DocumentPage[] = []

function pageStatusVariant(status: DocumentPage['status']) {
  if (status === 'failed') {
    return 'destructive' as const
  }
  if (status === 'succeeded') {
    return 'default' as const
  }
  return 'outline' as const
}

export function DocumentPagesView({ documentId }: { documentId: string }) {
  const [page, setPage] = useState(1)
  const [pageSize, setPageSize] = useState(20)
  const [selectedPageNo, setSelectedPageNo] = useState<number | null>(null)
  const pagesQuery = useDocumentPages(documentId, page, pageSize)
  const pages = pagesQuery.data?.items ?? EMPTY_PAGES
  const total = pagesQuery.data?.total ?? 0
  const pageCount = Math.max(1, Math.ceil(total / pageSize))
  const effectivePageNo = selectedPageNo ?? pages[0]?.page_no ?? null
  const pageDetailQuery = useDocumentPage(
    documentId,
    effectivePageNo ?? undefined,
  )

  const pageDetail = pageDetailQuery.data

  return (
    <section aria-label="资料页面" className="flex flex-col gap-3">
      <div className="flex items-center justify-between gap-2">
        <h2 className="text-lg font-medium">页面</h2>
        <span className="text-sm text-muted-foreground">共 {total} 页</span>
      </div>

      <QueryState
        isLoading={pagesQuery.isPending}
        isError={pagesQuery.isError}
        error={pagesQuery.error}
        isEmpty={
          !pagesQuery.isPending && !pagesQuery.isError && total === 0
        }
        emptyTitle="暂无页面"
        emptyDescription="资料解析完成后会在这里显示页面文本与图片。"
        onRetry={() => void pagesQuery.refetch()}
      >
        <div className="flex flex-col gap-3">
          <div className="overflow-hidden rounded-xl border">
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>页码</TableHead>
                  <TableHead>状态</TableHead>
                  <TableHead>提取方式</TableHead>
                  <TableHead>字符数</TableHead>
                  <TableHead>图片</TableHead>
                  <TableHead>错误</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {pages.map((documentPage) => (
                  <TableRow key={documentPage.page_no}>
                    <TableCell>
                      <Button
                        size="sm"
                        variant={
                          selectedPageNo === documentPage.page_no
                            ? 'default'
                            : 'outline'
                        }
                        aria-label={`查看第 ${documentPage.page_no} 页`}
                        onClick={() =>
                          setSelectedPageNo(documentPage.page_no)
                        }
                      >
                        {documentPage.page_no}
                      </Button>
                    </TableCell>
                    <TableCell>
                      <Badge variant={pageStatusVariant(documentPage.status)}>
                        {DOCUMENT_PAGE_STATUS_LABELS[documentPage.status]}
                      </Badge>
                    </TableCell>
                    <TableCell>
                      {documentPage.extraction_method
                        ? EXTRACTION_METHOD_LABELS[
                            documentPage.extraction_method
                          ]
                        : '—'}
                    </TableCell>
                    <TableCell>{documentPage.char_count}</TableCell>
                    <TableCell>
                      {documentPage.has_image ? '有' : '无'}
                    </TableCell>
                    <TableCell className="max-w-xs truncate">
                      {documentPage.error_message ?? '—'}
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </div>

          <div className="flex flex-wrap items-center justify-between gap-3 text-sm text-muted-foreground">
            <span>共 {total} 页</span>
            <div className="flex flex-wrap items-center gap-2">
              <label className="flex items-center gap-1.5">
                <span>每页</span>
                <select
                  aria-label="每页条数"
                  className="h-8 rounded-lg border border-input bg-transparent px-2 text-sm text-foreground outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30"
                  value={pageSize}
                  onChange={(event) => {
                    setPage(1)
                    setPageSize(Number(event.target.value))
                    setSelectedPageNo(null)
                  }}
                >
                  <option value={10}>10</option>
                  <option value={20}>20</option>
                  <option value={50}>50</option>
                </select>
              </label>
              <span>
                第 {page} / {pageCount} 页
              </span>
              <Button
                size="sm"
                variant="outline"
                disabled={page <= 1}
                onClick={() => {
                  setPage((current) => Math.max(1, current - 1))
                  setSelectedPageNo(null)
                }}
              >
                上一页
              </Button>
              <Button
                size="sm"
                variant="outline"
                disabled={page >= pageCount}
                onClick={() => {
                  setPage((current) => current + 1)
                  setSelectedPageNo(null)
                }}
              >
                下一页
              </Button>
            </div>
          </div>
        </div>
      </QueryState>

      {effectivePageNo === null ? (
        <p className="text-sm text-muted-foreground">
          选择页码查看正文和图片。
        </p>
      ) : (
        <div
          aria-label={`第 ${effectivePageNo} 页详情`}
          className="flex flex-col gap-3 rounded-xl border p-4"
        >
          <div className="flex items-center justify-between gap-2">
            <h3 className="font-medium">第 {effectivePageNo} 页</h3>
            {pageDetail?.extraction_method ? (
              <Badge variant="outline">
                {EXTRACTION_METHOD_LABELS[pageDetail.extraction_method]}
              </Badge>
            ) : null}
          </div>
          <QueryState
            isLoading={pageDetailQuery.isPending}
            isError={pageDetailQuery.isError}
            error={pageDetailQuery.error}
            onRetry={() => void pageDetailQuery.refetch()}
          >
            {pageDetail ? (
              <div className="flex flex-col gap-3">
                <div className="rounded-lg border bg-muted/30 p-3 text-sm leading-6 whitespace-pre-wrap">
                  {pageDetail.text?.trim()
                    ? pageDetail.text
                    : '该页没有文本'}
                </div>
                {pageDetail.image_base64 ? (
                  <img
                    alt={`第 ${pageDetail.page_no} 页图片`}
                    src={`data:${pageDetail.image_mime_type ?? 'image/png'};base64,${pageDetail.image_base64}`}
                    className="max-h-[480px] w-auto rounded-lg border"
                  />
                ) : (
                  <p className="text-sm text-muted-foreground">
                    该页没有图片
                  </p>
                )}
              </div>
            ) : null}
          </QueryState>
        </div>
      )}
    </section>
  )
}
