import { useState } from 'react'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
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
import { contentErrorMessage } from '@/features/content/content-hooks'
import { arrayBufferToBase64 } from '@/lib/base64'
import type { QuestionBank } from '@/lib/contracts/content'
import { useCreateDocument } from './content-hooks'

const SUPPORTED_EXTENSIONS = new Set([
  'pdf',
  'docx',
  'pptx',
  'xlsx',
  'png',
  'jpg',
  'jpeg',
  'webp',
  'bmp',
  'tiff',
])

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

function fileExtension(filename: string): string {
  const index = filename.lastIndexOf('.')
  return index < 0 ? '' : filename.slice(index + 1).toLowerCase()
}

interface DocumentUploadDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  banks: QuestionBank[]
}

export function DocumentUploadDialog({
  open,
  onOpenChange,
  banks,
}: DocumentUploadDialogProps) {
  const createMutation = useCreateDocument()
  const [file, setFile] = useState<File | null>(null)
  const [title, setTitle] = useState('')
  const [bankId, setBankId] = useState('')
  const [autoParse, setAutoParse] = useState(true)
  const [reading, setReading] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const pending = reading || createMutation.isPending

  async function submit() {
    setError(null)
    if (file === null) {
      setError('请选择上传文件')
      return
    }
    if (!SUPPORTED_EXTENSIONS.has(fileExtension(file.name))) {
      setError('不支持的文件类型')
      return
    }
    setReading(true)
    let contentBase64: string
    try {
      contentBase64 = await readFileAsBase64(file)
    } catch {
      setReading(false)
      setError('读取文件失败')
      return
    }
    setReading(false)
    try {
      await createMutation.mutateAsync({
        filename: file.name,
        content_base64: contentBase64,
        title: title.trim() === '' ? null : title.trim(),
        bank_id: bankId === '' ? null : bankId,
        auto_parse: autoParse,
      })
      toast.success('资料已上传')
      onOpenChange(false)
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
          <DialogTitle>上传资料</DialogTitle>
          <DialogDescription>
            支持 PDF、Word、PowerPoint、Excel 与图片。文件内容以 Base64 提交，可自动触发本地解析。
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
            <Label htmlFor="document-upload-file">文件</Label>
            <Input
              id="document-upload-file"
              type="file"
              accept=".pdf,.docx,.pptx,.xlsx,.png,.jpg,.jpeg,.webp,.bmp,.tiff"
              onChange={(event) => {
                setFile(event.target.files?.[0] ?? null)
                setError(null)
              }}
            />
          </div>
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="document-upload-title">标题</Label>
            <Input
              id="document-upload-title"
              placeholder="留空则使用文件名"
              value={title}
              onChange={(event) => setTitle(event.target.value)}
            />
          </div>
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="document-upload-bank">题库</Label>
            <select
              id="document-upload-bank"
              className={selectClassName}
              value={bankId}
              onChange={(event) => setBankId(event.target.value)}
            >
              <option value="">不关联题库</option>
              {banks.map((bank) => (
                <option key={bank.id} value={bank.id}>
                  {bank.name}
                </option>
              ))}
            </select>
          </div>
          <label className="flex items-center gap-2 text-sm">
            <Checkbox
              id="document-upload-auto-parse"
              aria-label="上传后自动解析"
              checked={autoParse}
              onCheckedChange={(checked) => setAutoParse(Boolean(checked))}
            />
            上传后自动解析
          </label>
          {error ? (
            <p role="alert" className="text-sm text-destructive">
              {error}
            </p>
          ) : null}
          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              disabled={pending}
              onClick={() => onOpenChange(false)}
            >
              取消
            </Button>
            <Button type="submit" disabled={pending}>
              {pending ? '上传中…' : '上传'}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
