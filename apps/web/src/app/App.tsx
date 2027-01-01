import { useMemo } from 'react'
import { BrowserRouter, Route, Routes } from 'react-router-dom'
import { AqbClientProvider } from '@/components/aqb-client-provider'
import { AppShell } from '@/components/layout/app-shell'
import { DashboardPage } from '@/features/dashboard/dashboard-page'
import { NotFoundPage } from '@/features/not-found/not-found-page'
import { SettingsPage } from '@/features/settings/settings-page'
import { createAqbClient } from '@/lib/client'

export default function App() {
  const client = useMemo(() => createAqbClient(), [])

  return (
    <AqbClientProvider client={client}>
      <BrowserRouter>
        <Routes>
          <Route element={<AppShell />}>
            <Route index element={<DashboardPage />} />
            <Route path="settings" element={<SettingsPage />} />
            <Route path="*" element={<NotFoundPage />} />
          </Route>
        </Routes>
      </BrowserRouter>
    </AqbClientProvider>
  )
}
