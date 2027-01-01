import { invoke } from '@tauri-apps/api/core'
import { AqbClientError } from './api-contract'
import { base64ToBlob } from './base64'
import { isTauriRuntime } from './client'
import type { ExportFile } from './contracts/content'

export interface SaveExportResult {
  filename: string
}

export function sanitizeFilename(filename: string): string {
  const base = filename.split(/[\\/]/).pop() ?? ''
  const cleaned = Array.from(base)
    .filter((character) => {
      const code = character.charCodeAt(0)
      return code >= 0x20 && code !== 0x7f
    })
    .join('')
    .trim()
  if (cleaned === '' || cleaned === '.' || cleaned === '..') {
    return 'questions-export'
  }
  return cleaned
}

function normalizeInvokeError(error: unknown): AqbClientError {
  if (error instanceof AqbClientError) {
    return error
  }
  if (typeof error === 'string') {
    return new AqbClientError(error.trim() === '' ? '保存导出文件失败' : error)
  }
  if (typeof error === 'object' && error !== null) {
    const record = error as Record<string, unknown>
    const code = typeof record.code === 'number' ? record.code : null
    const message =
      typeof record.message === 'string' && record.message.trim() !== ''
        ? record.message
        : '保存导出文件失败'
    return new AqbClientError(message, { code, data: error })
  }
  return new AqbClientError('保存导出文件失败')
}

export async function saveExportFile(
  exportFile: ExportFile,
): Promise<SaveExportResult> {
  const filename = sanitizeFilename(exportFile.filename)
  if (isTauriRuntime()) {
    try {
      return await invoke<SaveExportResult>('save_question_export', {
        filename,
        content_base64: exportFile.content_base64,
      })
    } catch (error) {
      throw normalizeInvokeError(error)
    }
  }

  const blob = base64ToBlob(
    exportFile.content_base64,
    exportFile.mime_type,
  )
  const hasObjectUrl = typeof URL.createObjectURL === 'function'
  const url = hasObjectUrl
    ? URL.createObjectURL(blob)
    : `data:${exportFile.mime_type};base64,${exportFile.content_base64}`
  const anchor = document.createElement('a')
  anchor.href = url
  anchor.download = filename
  anchor.rel = 'noopener'
  anchor.style.display = 'none'
  document.body.append(anchor)
  anchor.click()
  anchor.remove()
  if (hasObjectUrl) {
    setTimeout(() => URL.revokeObjectURL(url), 0)
  }
  return { filename }
}
