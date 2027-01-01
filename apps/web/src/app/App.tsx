import { useMemo } from 'react'
import { BrowserRouter, Route, Routes } from 'react-router-dom'
import { AqbClientProvider } from '@/components/aqb-client-provider'
import { AppShell } from '@/components/layout/app-shell'
import { Toaster } from '@/components/ui/sonner'
import { CategoriesPage } from '@/features/categories/categories-page'
import { AiProvidersPage } from '@/features/ai/ai-providers-page'
import { GeneratePage } from '@/features/ai/generate-page'
import { GenerationDetailPage } from '@/features/ai/generation-detail-page'
import { GenerationsPage } from '@/features/ai/generations-page'
import { DashboardPage } from '@/features/dashboard/dashboard-page'
import { DocumentDetailPage } from '@/features/documents/document-detail-page'
import { DocumentsPage } from '@/features/documents/documents-page'
import { KnowledgePointsPage } from '@/features/knowledge-points/knowledge-points-page'
import { JobsPage } from '@/features/jobs/jobs-page'
import { NotFoundPage } from '@/features/not-found/not-found-page'
import { QuestionBanksPage } from '@/features/question-banks/question-banks-page'
import { QuestionDetailPage } from '@/features/questions/question-detail-page'
import { QuestionEditorPage } from '@/features/questions/question-editor-page'
import { QuestionsPage } from '@/features/questions/questions-page'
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
            <Route path="banks" element={<QuestionBanksPage />} />
            <Route path="questions" element={<QuestionsPage />} />
            <Route path="questions/new" element={<QuestionEditorPage />} />
            <Route path="questions/:id" element={<QuestionDetailPage />} />
            <Route
              path="questions/:id/edit"
              element={<QuestionEditorPage />}
            />
            <Route path="categories" element={<CategoriesPage />} />
            <Route path="knowledge-points" element={<KnowledgePointsPage />} />
            <Route path="documents" element={<DocumentsPage />} />
            <Route path="documents/:id" element={<DocumentDetailPage />} />
            <Route path="ai/providers" element={<AiProvidersPage />} />
            <Route path="generate" element={<GeneratePage />} />
            <Route path="generations" element={<GenerationsPage />} />
            <Route
              path="generations/:id"
              element={<GenerationDetailPage />}
            />
            <Route path="jobs" element={<JobsPage />} />
            <Route path="settings" element={<SettingsPage />} />
            <Route path="*" element={<NotFoundPage />} />
          </Route>
        </Routes>
      </BrowserRouter>
      <Toaster />
    </AqbClientProvider>
  )
}
