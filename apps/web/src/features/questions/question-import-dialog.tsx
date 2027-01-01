import { useState } from 'react'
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
import { useAqbClient } from '@/lib/client-context'
import { arrayBufferToBase64 } from '@/lib/base64'
import type {
  ImportQuestions,
  ImportReport,
  QuestionBank,
} from '@/lib/contracts/content'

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

interface QuestionImportDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  banks: QuestionBank[]
}

export function QuestionImportDialog({
  open,
  onOpenChange,
  banks,
}: QuestionImportDialogProps) {
  const client = useAqbClient()
  const invalidate = useContentInvalidation()
  const [selectedBankId, setSelectedBankId] = useState(banks[0]?.id ?? '')
  const [file, setFile] = useState<File | null>(null)
  const [report, setReport] = useState<ImportReport | null>(null)
  const [error, setError] = useState<string | null>(null)

  const importMutation = useMutation({
    mutationFn: (request: ImportQuestions) =>
      client.questions.import(request),
  })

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
      const result = await importMutation.mutateAsync({
        bank_id: selectedBankId,
        filename: file.name,
        content_base64: contentBase64,
      })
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
          <DialogTitle>导入题目</DialogTitle>
          <DialogDescription>
            支持 JSON / XLSX。导入强制使用目标题库、approved 与 import 来源，逐行报告失败原因。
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
              }}
            />
          </div>
          {error ? (
            <p role="alert" className="text-sm text-destructive">
              {error}
            </p>
          ) : null}
          {report ? (
            <div
              role="status"
              className="flex flex-col gap-2 rounded-lg border bg-muted/30 p-3 text-sm"
            >
              <p className="font-medium">
                成功 {report.imported} 题，失败 {report.failed} 行
              </p>
              {report.errors.length > 0 ? (
                <ul className="list-inside list-disc space-y-1 text-destructive">
                  {report.errors.map((rowError) => (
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
              disabled={importMutation.isPending}
              onClick={() => onOpenChange(false)}
            >
              关闭
            </Button>
            <Button type="submit" disabled={importMutation.isPending}>
              {importMutation.isPending ? '导入中…' : '导入'}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
