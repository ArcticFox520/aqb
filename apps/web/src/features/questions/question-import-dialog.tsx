import { useEffect, useRef, useState } from 'react'
import { useMutation } from '@tanstack/react-query'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import {
  contentErrorMessage,
  useContentInvalidation,
} from '@/features/content/content-hooks'
import {
  isJobActive,
  useJob,
} from '@/features/jobs/content-hooks'
import { JOB_STATUS_LABELS } from '@/features/jobs/labels'
import { useAqbClient } from '@/lib/client-context'
import { arrayBufferToBase64 } from '@/lib/base64'
import type {
  ImportQuestions,
  ImportReport,
  QuestionBank,
} from '@/lib/contracts/content'
import type { Job } from '@/lib/contracts/jobs'

const selectClassName =
  'h-8 w-full rounded-lg border border-input bg-transparent px-2.5 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30'

function readFileAsBase64(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => {
      if (reader.result instanceof ArrayBuffer) {
        resolve(arrayBufferToBase64(reader.result))
      } else {
        reject(new Error('读取文件失败'))
      }
    }
    reader.onerror = () => reject(new Error('读取文件失败'))
    reader.readAsArrayBuffer(file)
  })
}

function parseImportReport(value: unknown): ImportReport | null {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) {
    return null
  }
  const record = value as Record<string, unknown>
  if (
    typeof record.imported !== 'number' ||
    typeof record.failed !== 'number'
  ) {
    return null
  }
  return {
    imported: record.imported,
    failed: record.failed,
    errors: Array.isArray(record.errors)
      ? (record.errors as ImportReport['errors'])
      : [],
  }
}

function jobResult(job: Job): unknown {
  return job.result
}

interface QuestionImportDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  banks: QuestionBank[]
  mode?: 'sync' | 'async'
}

export function QuestionImportDialog({
  open,
  onOpenChange,
  banks,
  mode = 'sync',
}: QuestionImportDialogProps) {
  const client = useAqbClient()
  const invalidate = useContentInvalidation()
  const [selectedBankId, setSelectedBankId] = useState(banks[0]?.id ?? '')
  const [file, setFile] = useState<File | null>(null)
  const [report, setReport] = useState<ImportReport | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [jobId, setJobId] = useState<string | null>(null)
  const handledJobRef = useRef<string | null>(null)
  const jobQuery = useJob(jobId ?? undefined)
  const job = jobQuery.data

  const importMutation = useMutation({
    mutationFn: (request: ImportQuestions) =>
      client.questions.import(request),
  })
  const asyncMutation = useMutation({
    mutationFn: (request: ImportQuestions) =>
      client.questions.importAsync(request),
  })

  useEffect(() => {
    if (mode !== 'async' || job === undefined) {
      return
    }
    if (isJobActive(job.status) || handledJobRef.current === job.id) {
      return
    }
    handledJobRef.current = job.id
    if (job.status === 'failed' || job.status === 'cancelled') {
      const message =
        job.status === 'cancelled'
          ? '导入任务已取消'
          : (job.error_message ?? '导入任务失败')
      toast.error(message)
      return
    }
    const result = parseImportReport(jobResult(job))
    if (result === null) {
      toast.error('导入任务未返回结果')
      return
    }
    if (result.imported > 0) {
      void invalidate.questions()
      void invalidate.tags()
    }
    if (result.failed === 0 && result.imported > 0) {
      toast.success(`已导入 ${result.imported} 题`)
    } else if (result.failed > 0) {
      toast.error(`导入完成，但 ${result.failed} 行失败`)
    } else {
      toast.error('没有题目被导入')
    }
  }, [invalidate, job, mode])

  const asyncTerminal =
    mode === 'async' && job !== undefined && !isJobActive(job.status)
  const asyncReport =
    asyncTerminal &&
    job !== undefined &&
    (job.status === 'succeeded' || job.status === 'partial')
      ? parseImportReport(jobResult(job))
      : null
  let asyncError: string | null = null
  if (asyncTerminal && job !== undefined) {
    if (job.status === 'failed' || job.status === 'cancelled') {
      asyncError =
        job.status === 'cancelled'
          ? '导入任务已取消'
          : (job.error_message ?? '导入任务失败')
    } else if (asyncReport === null) {
      asyncError = '导入任务未返回结果'
    }
  }
  const displayReport = report ?? asyncReport
  const displayError = error ?? asyncError

  async function submit() {
    setError(null)
    setReport(null)
    if (selectedBankId === '') {
      setError('请选择目标题库')
      return
    }
    if (file === null) {
      setError('请选择导入文件')
      return
    }
    try {
      const contentBase64 = await readFileAsBase64(file)
      const request = {
        bank_id: selectedBankId,
        filename: file.name,
        content_base64: contentBase64,
      }
      if (mode === 'async') {
        setJobId(null)
        handledJobRef.current = null
        const created = await asyncMutation.mutateAsync(request)
        setJobId(created.id)
        toast.success('已创建后台导入任务')
        return
      }
      const result = await importMutation.mutateAsync(request)
      setReport(result)
      if (result.imported > 0) {
        await invalidate.questions()
        await invalidate.tags()
      }
      if (result.failed === 0 && result.imported > 0) {
        toast.success(`已导入 ${result.imported} 题`)
      } else if (result.failed > 0) {
        toast.error(`导入完成，但 ${result.failed} 行失败`)
      } else {
        toast.error('没有题目被导入')
      }
    } catch (caught) {
      const message = contentErrorMessage(caught)
      setError(message)
      toast.error(message)
    }
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-xl">
        <DialogHeader>
          <DialogTitle>{mode === 'async' ? '后台导入题目' : '导入题目'}</DialogTitle>
          <DialogDescription>
            {mode === 'async'
              ? '支持 JSON / XLSX。创建后台导入任务，关闭对话框后任务仍会继续执行。'
              : '支持 JSON / XLSX。导入强制使用目标题库、approved 与 import 来源，逐行报告失败原因。'}
          </DialogDescription>
        </DialogHeader>

        <form
          className="flex flex-col gap-3"
          onSubmit={(event) => {
            event.preventDefault()
            void submit()
          }}
        >
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="question-import-bank">目标题库</Label>
            <select
              id="question-import-bank"
              className={selectClassName}
              value={selectedBankId}
              onChange={(event) => setSelectedBankId(event.target.value)}
            >
              <option value="">请选择题库</option>
              {banks.map((bank) => (
                <option key={bank.id} value={bank.id}>
                  {bank.name}
                </option>
              ))}
            </select>
          </div>
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="question-import-file">文件</Label>
            <Input
              id="question-import-file"
              type="file"
              accept=".json,.xlsx"
              onChange={(event) => {
                setFile(event.target.files?.[0] ?? null)
                setReport(null)
                setError(null)
                setJobId(null)
                handledJobRef.current = null
              }}
            />
          </div>
          {mode === 'async' && jobId ? (
            <div
              role="status"
              className="flex flex-col gap-2 rounded-lg border bg-muted/30 p-3 text-sm"
            >
              <p className="font-medium">
                导入任务：{job ? JOB_STATUS_LABELS[job.status] : '已创建'}
              </p>
              {job ? (
                <>
                  <div
                    role="progressbar"
                    aria-label="导入任务进度"
                    aria-valuemin={0}
                    aria-valuemax={100}
                    aria-valuenow={job.progress}
                    className="h-2 w-full overflow-hidden rounded bg-muted"
                  >
                    <div
                      className="h-full bg-primary transition-[width]"
                      style={{
                        width: `${Math.min(100, Math.max(0, job.progress))}%`,
                      }}
                    />
                  </div>
                  <p className="text-muted-foreground">
                    进度 {job.progress}% · 第 {job.attempt}/{job.max_attempts} 次尝试
                  </p>
                  {job.error_message ? (
                    <p className="text-destructive">{job.error_message}</p>
                  ) : null}
                </>
              ) : (
                <p className="text-muted-foreground">任务状态加载中…</p>
              )}
            </div>
          ) : null}
          {displayError ? (
            <p role="alert" className="text-sm text-destructive">
              {displayError}
            </p>
          ) : null}
          {displayReport ? (
            <div
              role="status"
              className="flex flex-col gap-2 rounded-lg border bg-muted/30 p-3 text-sm"
            >
              <p className="font-medium">
                成功 {displayReport.imported} 题，失败 {displayReport.failed} 行
              </p>
              {displayReport.errors.length > 0 ? (
                <ul className="list-inside list-disc space-y-1 text-destructive">
                  {displayReport.errors.map((rowError) => (
                    <li key={`${rowError.row}-${rowError.message}`}>
                      第 {rowError.row} 行：{rowError.message}
                    </li>
                  ))}
                </ul>
              ) : null}
            </div>
          ) : null}
          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              disabled={importMutation.isPending || asyncMutation.isPending}
              onClick={() => onOpenChange(false)}
            >
              关闭
            </Button>
            <Button
              type="submit"
              disabled={importMutation.isPending || asyncMutation.isPending}
            >
              {importMutation.isPending || asyncMutation.isPending
                ? mode === 'async'
                  ? '创建中…'
                  : '导入中…'
                : mode === 'async'
                  ? '开始导入任务'
                  : '导入'}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
