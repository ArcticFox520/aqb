import { useMemo } from 'react'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useAqbClient } from '@/lib/client-context'
import type {
  CreateDocument,
  DocumentFilter,
  DocumentOcrRequest,
  DocumentParseRequest,
} from '@/lib/contracts/documents'
import { invalidatePrefix, queryKeys } from '@/lib/query-keys'

export function useDocuments(
  filter: DocumentFilter = {},
  enabled = true,
) {
  const client = useAqbClient()
  return useQuery({
    queryKey: queryKeys.documents.list(filter),
    queryFn: () => client.documents.list(filter),
    enabled,
  })
}

export function useDocument(id?: string) {
  const client = useAqbClient()
  return useQuery({
    queryKey: queryKeys.documents.detail(id ?? ''),
    queryFn: () => client.documents.get(id ?? ''),
    enabled: Boolean(id),
  })
}

export function useDocumentPages(
  id?: string,
  page = 1,
  pageSize = 20,
) {
  const client = useAqbClient()
  return useQuery({
    queryKey: queryKeys.documents.pages(id ?? '', page, pageSize),
    queryFn: () => client.documents.listPages(id ?? '', page, pageSize),
    enabled: Boolean(id),
  })
}

export function useDocumentPage(id?: string, pageNo?: number) {
  const client = useAqbClient()
  return useQuery({
    queryKey: queryKeys.documents.page(id ?? '', pageNo ?? 0),
    queryFn: () => client.documents.getPage(id ?? '', pageNo ?? 0),
    enabled: Boolean(id) && pageNo !== undefined && pageNo > 0,
  })
}

export function useDocumentCapabilities() {
  const client = useAqbClient()
  return useQuery({
    queryKey: queryKeys.documents.capabilities(),
    queryFn: () => client.documents.capabilities(),
  })
}

export function useDocumentInvalidation() {
  const queryClient = useQueryClient()
  return useMemo(
    () => ({
      documents: () =>
        invalidatePrefix(queryClient, queryKeys.documents.all),
      jobs: () => invalidatePrefix(queryClient, queryKeys.jobs.all),
    }),
    [queryClient],
  )
}

export function useCreateDocument() {
  const client = useAqbClient()
  const invalidate = useDocumentInvalidation()
  return useMutation({
    mutationFn: (request: CreateDocument) => client.documents.create(request),
    onSuccess: () =>
      Promise.all([invalidate.documents(), invalidate.jobs()]),
  })
}

export function useDeleteDocument() {
  const client = useAqbClient()
  const invalidate = useDocumentInvalidation()
  return useMutation({
    mutationFn: (id: string) => client.documents.delete(id),
    onSuccess: () =>
      Promise.all([invalidate.documents(), invalidate.jobs()]),
  })
}

export function useParseDocument() {
  const client = useAqbClient()
  const invalidate = useDocumentInvalidation()
  return useMutation({
    mutationFn: ({
      id,
      request,
    }: {
      id: string
      request?: DocumentParseRequest
    }) => client.documents.parse(id, request),
    onSuccess: () =>
      Promise.all([invalidate.documents(), invalidate.jobs()]),
  })
}

export function useOcrDocument() {
  const client = useAqbClient()
  const invalidate = useDocumentInvalidation()
  return useMutation({
    mutationFn: ({
      id,
      request,
    }: {
      id: string
      request?: DocumentOcrRequest
    }) => client.documents.ocr(id, request),
    onSuccess: () =>
      Promise.all([invalidate.documents(), invalidate.jobs()]),
  })
}
