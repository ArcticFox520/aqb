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
import { PracticePage } from '@/features/practice/practice-page'
import { PracticeSessionPage } from '@/features/practice/practice-session-page'
import { GradingPage } from '@/features/grading/grading-page'
import { GradingDetailPage } from '@/features/grading/grading-detail-page'
import { MistakesPage } from '@/features/mistakes/mistakes-page'
import { FavoritesPage } from '@/features/favorites/favorites-page'
import { ReviewsPage } from '@/features/reviews/reviews-page'
import { ExamsPage } from '@/features/exams/exams-page'
import { ExamDetailPage } from '@/features/exams/exam-detail-page'
import { ExamAttemptPage } from '@/features/exams/exam-attempt-page'
import { StatisticsPage } from '@/features/statistics/statistics-page'
import { SettingsPage } from '@/features/settings/settings-page'
import { BackupsPage } from '@/features/backups/backups-page'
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
            <Route path="practice" element={<PracticePage />} />
            <Route path="practice/sessions/:id" element={<PracticeSessionPage />} />
            <Route path="grading" element={<GradingPage />} />
            <Route path="grading/:id" element={<GradingDetailPage />} />
            <Route path="mistakes" element={<MistakesPage />} />
            <Route path="favorites" element={<FavoritesPage />} />
            <Route path="reviews" element={<ReviewsPage />} />
            <Route path="exams" element={<ExamsPage />} />
            <Route path="exams/:id" element={<ExamDetailPage />} />
            <Route path="exams/attempts/:id" element={<ExamAttemptPage />} />
            <Route path="statistics" element={<StatisticsPage />} />
            <Route path="settings" element={<SettingsPage />} />
            <Route path="backups" element={<BackupsPage />} />
            <Route path="*" element={<NotFoundPage />} />
          </Route>
        </Routes>
      </BrowserRouter>
      <Toaster />
    </AqbClientProvider>
  )
}
