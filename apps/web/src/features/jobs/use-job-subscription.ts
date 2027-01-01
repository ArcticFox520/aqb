import { useEffect, useRef, useState } from 'react'
import { useQueryClient, type QueryClient } from '@tanstack/react-query'
import { useAqbClient } from '@/lib/client-context'
import type {
  Job,
  JobStatus,
  JobStreamEvent,
} from '@/lib/contracts/jobs'
import {
  delayWithAbort,
  isTerminalJobStreamEvent,
} from '@/lib/job-stream'
import { queryKeys } from '@/lib/query-keys'

export type JobSubscriptionMode =
  | 'idle'
  | 'connecting'
  | 'subscribed'
  | 'polling'

export interface UseJobSubscriptionOptions {
  enabled?: boolean
  initialLastEventId?: number | null
  onEvent?: (event: JobStreamEvent, jobId: string) => void
  onTerminal?: (event: JobStreamEvent, jobId: string) => void
  onFallback?: (jobId: string) => void
  onModeChange?: (mode: JobSubscriptionMode) => void
  reconnectBaseDelayMs?: number
  reconnectMaxDelayMs?: number
}

const DEFAULT_RECONNECT_BASE_DELAY_MS = 1_000
const DEFAULT_RECONNECT_MAX_DELAY_MS = 30_000

function asRecord(value: unknown): Record<string, unknown> | null {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null
}

function applyJobStreamEvent(
  queryClient: QueryClient,
  jobId: string,
  event: JobStreamEvent,
): void {
  if (event.type === 'snapshot') {
    queryClient.setQueryData<Job>(
      queryKeys.jobs.detail(jobId),
      event.snapshot.job,
    )
    void queryClient.invalidateQueries({
      queryKey: queryKeys.jobs.logsAll(jobId),
    })
    return
  }
  if (event.type === 'error') {
    return
  }
  const eventType = event.event.event_type
  if (eventType === 'log') {
    void queryClient.invalidateQueries({
      queryKey: queryKeys.jobs.logsAll(jobId),
    })
    return
  }
  if (eventType === 'progress') {
    const payload = asRecord(event.event.payload)
    queryClient.setQueryData<Job>(
      queryKeys.jobs.detail(jobId),
      (current) => {
        if (!current) {
          return current
        }
        const next: Job = {
          ...current,
          updated_at: event.event.created_at,
        }
        const progress = payload?.progress
        if (typeof progress === 'number' && Number.isFinite(progress)) {
          next.progress = Math.min(100, Math.max(0, progress))
        }
        const status = payload?.status
        if (typeof status === 'string') {
          next.status = status as JobStatus
        }
        const cancelRequested = payload?.cancel_requested
        if (typeof cancelRequested === 'boolean') {
          next.cancel_requested = cancelRequested
        }
        return next
      },
    )
    return
  }
  void queryClient.invalidateQueries({
    queryKey: queryKeys.jobs.detail(jobId),
  })
}

function aggregateMode(
  modes: Map<string, JobSubscriptionMode>,
): JobSubscriptionMode {
  const values = [...modes.values()]
  if (values.length === 0) {
    return 'idle'
  }
  if (values.some((mode) => mode === 'polling')) {
    return 'polling'
  }
  if (values.every((mode) => mode === 'subscribed')) {
    return 'subscribed'
  }
  if (
    values.some(
      (mode) => mode === 'connecting' || mode === 'subscribed',
    )
  ) {
    return 'connecting'
  }
  return 'idle'
}

function useJobStreams(
  jobIds: readonly string[],
  options: UseJobSubscriptionOptions = {},
): JobSubscriptionMode {
  const client = useAqbClient()
  const queryClient = useQueryClient()
  const optionsRef = useRef(options)
  useEffect(() => {
    optionsRef.current = options
  })
  const idsKey = Array.from(new Set(jobIds.filter((id) => id !== '')))
    .sort()
    .join('\u0000')
  const enabled = options.enabled ?? true
  const [mode, setMode] = useState<JobSubscriptionMode>('idle')
  const lastModeRef = useRef<JobSubscriptionMode>('idle')

  useEffect(() => {
    if (!enabled || idsKey === '') {
      if (lastModeRef.current !== 'idle') {
        lastModeRef.current = 'idle'
        setMode('idle')
        optionsRef.current.onModeChange?.('idle')
      }
      return
    }
    const ids = idsKey.split('\u0000')
    const parent = new AbortController()
    const localModes = new Map<string, JobSubscriptionMode>()
    const publishMode = () => {
      if (parent.signal.aborted) {
        return
      }
      const next = aggregateMode(localModes)
      if (next !== lastModeRef.current) {
        lastModeRef.current = next
        setMode(next)
        optionsRef.current.onModeChange?.(next)
      }
    }
    for (const id of ids) {
      localModes.set(id, 'connecting')
    }
    publishMode()

    const baseDelay = Math.max(
      0,
      optionsRef.current.reconnectBaseDelayMs ??
        DEFAULT_RECONNECT_BASE_DELAY_MS,
    )
    const maxDelay = Math.max(
      baseDelay,
      optionsRef.current.reconnectMaxDelayMs ??
        DEFAULT_RECONNECT_MAX_DELAY_MS,
    )

    const run = async (id: string) => {
      let lastEventId = optionsRef.current.initialLastEventId ?? null
      let failures = 0
      let fallbackNotified = false
      while (!parent.signal.aborted) {
        const controller = new AbortController()
        const onParentAbort = () => controller.abort()
        parent.signal.addEventListener('abort', onParentAbort, {
          once: true,
        })
        let finished = false
        try {
          await client.jobs.subscribe(id, {
            lastEventId,
            signal: controller.signal,
            onEvent: (event) => {
              if (parent.signal.aborted) {
                return
              }
              if (event.id !== null) {
                lastEventId = event.id
              }
              applyJobStreamEvent(queryClient, id, event)
              optionsRef.current.onEvent?.(event, id)
              if (event.type === 'error') {
                controller.abort()
                return
              }
              if (isTerminalJobStreamEvent(event)) {
                finished = true
                optionsRef.current.onTerminal?.(event, id)
                controller.abort()
                return
              }
              failures = 0
              fallbackNotified = false
              localModes.set(id, 'subscribed')
              publishMode()
            },
          })
        } catch {
          // A rejected connection is retried below; polling covers the gap.
        } finally {
          parent.signal.removeEventListener('abort', onParentAbort)
        }
        if (parent.signal.aborted) {
          return
        }
        if (finished) {
          localModes.set(id, 'subscribed')
          publishMode()
          return
        }
        failures += 1
        localModes.set(id, 'polling')
        publishMode()
        if (!fallbackNotified) {
          fallbackNotified = true
          optionsRef.current.onFallback?.(id)
        }
        const delay = Math.min(baseDelay * 2 ** (failures - 1), maxDelay)
        await delayWithAbort(delay, parent.signal)
      }
    }

    for (const id of ids) {
      void run(id)
    }
    return () => {
      parent.abort()
    }
  }, [client, enabled, idsKey, queryClient])

  return mode
}

export function useJobSubscription(
  jobId: string | undefined,
  options: UseJobSubscriptionOptions = {},
): JobSubscriptionMode {
  return useJobStreams(jobId === undefined ? [] : [jobId], options)
}

export function useJobSubscriptions(
  jobIds: readonly string[],
  options: UseJobSubscriptionOptions = {},
): JobSubscriptionMode {
  return useJobStreams(jobIds, options)
}
