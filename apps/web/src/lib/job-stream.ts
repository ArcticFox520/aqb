import type {
  Job,
  JobEvent,
  JobLog,
  JobSnapshot,
  JobStreamEvent,
} from './contracts/jobs'

export interface ParsedSseEvent {
  event: string
  id: number | null
  data: string
}

/**
 * Incremental SSE block parser. It accepts arbitrary chunk boundaries and
 * handles CRLF, multi-line data, comments and numeric Last-Event-IDs.
 */
export class SseParser {
  private buffer = ''
  private eventName = ''
  private dataLines: string[] = []
  private lastId: number | null = null

  push(chunk: string): ParsedSseEvent[] {
    this.buffer += chunk
    const events: ParsedSseEvent[] = []
    let newline = this.buffer.indexOf('\n')
    while (newline !== -1) {
      let line = this.buffer.slice(0, newline)
      this.buffer = this.buffer.slice(newline + 1)
      if (line.endsWith('\r')) {
        line = line.slice(0, -1)
      }
      this.processLine(line, events)
      newline = this.buffer.indexOf('\n')
    }
    return events
  }

  finish(): ParsedSseEvent[] {
    const events: ParsedSseEvent[] = []
    if (this.buffer !== '') {
      let line = this.buffer
      this.buffer = ''
      if (line.endsWith('\r')) {
        line = line.slice(0, -1)
      }
      this.processLine(line, events)
    }
    this.dispatch(events)
    return events
  }

  get lastEventId(): number | null {
    return this.lastId
  }

  private processLine(line: string, events: ParsedSseEvent[]): void {
    if (line === '') {
      this.dispatch(events)
      return
    }
    if (line.startsWith(':')) {
      return
    }
    const separator = line.indexOf(':')
    const field = separator === -1 ? line : line.slice(0, separator)
    let value = separator === -1 ? '' : line.slice(separator + 1)
    if (value.startsWith(' ')) {
      value = value.slice(1)
    }
    switch (field) {
      case 'event':
        this.eventName = value
        break
      case 'data':
        this.dataLines.push(value)
        break
      case 'id': {
        if (value.includes('\0')) {
          break
        }
        const parsed = Number(value)
        if (Number.isInteger(parsed) && parsed >= 0) {
          this.lastId = parsed
        }
        break
      }
      default:
        break
    }
  }

  private dispatch(events: ParsedSseEvent[]): void {
    if (this.dataLines.length > 0 || this.eventName !== '') {
      events.push({
        event: this.eventName === '' ? 'message' : this.eventName,
        id: this.lastId,
        data: this.dataLines.join('\n'),
      })
    }
    this.eventName = ''
    this.dataLines = []
  }
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function parseJson(data: string): unknown {
  try {
    return JSON.parse(data) as unknown
  } catch {
    return null
  }
}

export function parseJobStreamEvent(
  parsed: ParsedSseEvent,
): JobStreamEvent | null {
  if (parsed.event === 'snapshot') {
    const data = parseJson(parsed.data)
    if (!isRecord(data) || !isRecord(data.job)) {
      return { type: 'error', id: parsed.id, message: '任务快照格式无效' }
    }
    const snapshot: JobSnapshot = {
      job: data.job as unknown as Job,
      logs: Array.isArray(data.logs) ? (data.logs as JobLog[]) : [],
      latest_event_id:
        typeof data.latest_event_id === 'number'
          ? data.latest_event_id
          : (parsed.id ?? 0),
    }
    const snapshotId = parsed.id ?? snapshot.latest_event_id
    return { type: 'snapshot', id: snapshotId, snapshot }
  }
  if (parsed.event === 'error') {
    const data = parseJson(parsed.data)
    const message =
      isRecord(data) && typeof data.message === 'string'
        ? data.message
        : '任务事件流发生错误'
    return { type: 'error', id: parsed.id, message }
  }
  const data = parseJson(parsed.data)
  if (
    !isRecord(data) ||
    (typeof data.id !== 'number' &&
      typeof data.job_id !== 'string' &&
      typeof data.event_type !== 'string')
  ) {
    return { type: 'error', id: parsed.id, message: '任务事件数据格式无效' }
  }
  const dataId = typeof data.id === 'number' ? data.id : null
  const event: JobEvent = {
    id: dataId ?? parsed.id ?? 0,
    job_id: typeof data.job_id === 'string' ? data.job_id : '',
    event_type:
      typeof data.event_type === 'string' ? data.event_type : parsed.event,
    payload: data.payload === undefined ? {} : data.payload,
    created_at: typeof data.created_at === 'number' ? data.created_at : 0,
  }
  return { type: 'event', id: parsed.id ?? dataId, event }
}

export function isTerminalJobEventType(eventType: string): boolean {
  return (
    eventType === 'succeeded' ||
    eventType === 'partial' ||
    eventType === 'failed' ||
    eventType === 'cancelled'
  )
}

export function isTerminalJobStreamEvent(event: JobStreamEvent): boolean {
  if (event.type === 'snapshot') {
    const status = event.snapshot.job.status
    return status !== 'pending' && status !== 'running'
  }
  if (event.type === 'event') {
    return isTerminalJobEventType(event.event.event_type)
  }
  return false
}

export async function readSseStream(
  stream: ReadableStream<Uint8Array>,
  onEvent: (event: ParsedSseEvent) => void,
  signal?: AbortSignal,
): Promise<void> {
  const reader = stream.getReader()
  const decoder = new TextDecoder()
  const parser = new SseParser()
  const cancel = () => {
    void reader.cancel().catch(() => {})
  }
  if (signal?.aborted) {
    cancel()
    reader.releaseLock()
    return
  }
  signal?.addEventListener('abort', cancel, { once: true })
  try {
    while (true) {
      const { done, value } = await reader.read()
      if (done) {
        break
      }
      if (signal?.aborted) {
        return
      }
      const chunk = decoder.decode(value, { stream: true })
      for (const event of parser.push(chunk)) {
        onEvent(event)
      }
    }
    if (signal?.aborted) {
      return
    }
    const tail = decoder.decode()
    for (const event of parser.push(tail)) {
      onEvent(event)
    }
    for (const event of parser.finish()) {
      onEvent(event)
    }
  } finally {
    signal?.removeEventListener('abort', cancel)
    reader.releaseLock()
  }
}

export function delayWithAbort(
  milliseconds: number,
  signal?: AbortSignal,
): Promise<void> {
  if (signal?.aborted) {
    return Promise.resolve()
  }
  return new Promise((resolve) => {
    const timer = setTimeout(() => {
      signal?.removeEventListener('abort', onAbort)
      resolve()
    }, milliseconds)
    function onAbort() {
      clearTimeout(timer)
      signal?.removeEventListener('abort', onAbort)
      resolve()
    }
    signal?.addEventListener('abort', onAbort, { once: true })
  })
}
