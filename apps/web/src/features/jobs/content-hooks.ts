import { useMemo } from 'react'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useAqbClient } from '@/lib/client-context'
import type { Page } from '@/lib/contracts/content'
import type { Job, JobFilter, JobStatus } from '@/lib/contracts/jobs'
import { invalidatePrefix, queryKeys } from '@/lib/query-keys'

export const ACTIVE_POLL_INTERVAL_MS = 2_000

export interface JobQueryOptions {
  poll?: boolean
}

export function isJobActive(status: JobStatus): boolean {
  return status === 'pending' || status === 'running'
}

export function jobsRefetchInterval(data?: Page<Job>): number | false {
  return data?.items.some((job) => isJobActive(job.status))
    ? ACTIVE_POLL_INTERVAL_MS
    : false
}

export function jobRefetchInterval(job?: Job): number | false {
  return job !== undefined && isJobActive(job.status)
    ? ACTIVE_POLL_INTERVAL_MS
    : false
}

export function useJobs(filter: JobFilter = {}, options: JobQueryOptions = {}) {
  const client = useAqbClient()
  return useQuery({
    queryKey: queryKeys.jobs.list(filter),
    queryFn: () => client.jobs.list(filter),
    refetchInterval: (query) =>
      options.poll === false ? false : jobsRefetchInterval(query.state.data),
  })
}

export function useJob(id?: string, options: JobQueryOptions = {}) {
  const client = useAqbClient()
  return useQuery({
    queryKey: queryKeys.jobs.detail(id ?? ''),
    queryFn: () => client.jobs.get(id ?? ''),
    enabled: Boolean(id),
    refetchInterval: (query) =>
      options.poll === false ? false : jobRefetchInterval(query.state.data),
  })
}

export function useJobLogs(
  id?: string,
  page = 1,
  pageSize = 20,
  active = false,
  options: JobQueryOptions = {},
) {
  const client = useAqbClient()
  return useQuery({
    queryKey: queryKeys.jobs.logs(id ?? '', page, pageSize),
    queryFn: () => client.jobs.logs(id ?? '', page, pageSize),
    enabled: Boolean(id),
    refetchInterval:
      options.poll === false
        ? false
        : active
          ? ACTIVE_POLL_INTERVAL_MS
          : false,
  })
}

export function useJobInvalidation() {
  const queryClient = useQueryClient()
  return useMemo(
    () => ({
      jobs: () => invalidatePrefix(queryClient, queryKeys.jobs.all),
    }),
    [queryClient],
  )
}

export function useCancelJob() {
  const client = useAqbClient()
  const invalidate = useJobInvalidation()
  return useMutation({
    mutationFn: (id: string) => client.jobs.cancel(id),
    onSuccess: () => invalidate.jobs(),
  })
}
