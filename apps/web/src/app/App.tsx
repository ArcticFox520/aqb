import { useMemo } from 'react'
import { BrowserRouter, Route, Routes } from 'react-router-dom'
import { AqbClientProvider } from '@/components/aqb-client-provider'
import { AppShell } from '@/components/layout/app-shell'
import { Toaster } from '@/components/ui/sonner'
import { DashboardPage } from '@/features/dashboard/dashboard-page'
import { NotFoundPage } from '@/features/not-found/not-found-page'
import { SettingsPage } from '@/features/settings/settings-page'
import { createAqbClient } from '@/lib/client'

function RoutePlaceholder({ title }: { title: string }) {
  return (
    <div className="mx-auto max-w-3xl py-12">
      <p className="text-[11px] font-medium tracking-[0.22em] text-muted-foreground uppercase">
        Phase 3 · Question Bank Core
      </p>
      <h1 className="mt-2 text-3xl font-semibold tracking-tight">{title}</h1>
      <p className="mt-3 text-sm leading-6 text-muted-foreground">
        题库核心页面已接入路由，具体交互将在本阶段后续任务中补齐。
      </p>
    </div>
  )
}

export default function App() {
  const client = useMemo(() => createAqbClient(), [])

  return (
    <AqbClientProvider client={client}>
      <BrowserRouter>
        <Routes>
          <Route element={<AppShell />}>
            <Route index element={<DashboardPage />} />
            <Route path="banks" element={<RoutePlaceholder title="题库" />} />
            <Route
              path="questions"
              element={<RoutePlaceholder title="题目" />}
            />
            <Route
              path="questions/new"
              element={<RoutePlaceholder title="新建题目" />}
            />
            <Route
              path="questions/:id"
              element={<RoutePlaceholder title="题目详情" />}
            />
            <Route
              path="questions/:id/edit"
              element={<RoutePlaceholder title="编辑题目" />}
            />
            <Route
              path="categories"
              element={<RoutePlaceholder title="分类" />}
            />
            <Route
              path="knowledge-points"
              element={<RoutePlaceholder title="知识点" />}
            />
            <Route path="settings" element={<SettingsPage />} />
            <Route path="*" element={<NotFoundPage />} />
          </Route>
        </Routes>
      </BrowserRouter>
      <Toaster />
    </AqbClientProvider>
  )
}
