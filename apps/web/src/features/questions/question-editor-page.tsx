import { useParams } from 'react-router-dom'
import { QueryState } from '@/components/query-state'
import {
  useQuestion,
  useQuestionBanks,
} from '@/features/content/content-hooks'
import type { QuestionBank } from '@/lib/contracts/content'
import { QuestionForm } from './question-form'

const EMPTY_BANKS: QuestionBank[] = []

export function QuestionEditorPage() {
  const params = useParams<{ id?: string }>()
  const id = params.id
  const editing = id !== undefined && id !== ''
  const banksQuery = useQuestionBanks()
  const banks = banksQuery.data?.items ?? EMPTY_BANKS
  const questionQuery = useQuestion(editing ? id : undefined)

  return (
    <div className="mx-auto flex max-w-5xl flex-col gap-5">
      <header className="space-y-1">
        <p className="text-[11px] font-medium tracking-[0.22em] text-muted-foreground uppercase">
          Phase 3 · Question Bank Core
        </p>
        <h1 className="text-3xl font-semibold tracking-tight">
          {editing ? '编辑题目' : '新建题目'}
        </h1>
        <p className="max-w-3xl text-sm leading-6 text-muted-foreground">
          题干、7 种题型答案、评分标准、分类、知识点与标签在同一表单中维护。来源在 Phase 3
          编辑页只读展示，不提供资料选择器。
        </p>
      </header>

      {editing ? (
        <QueryState
          isLoading={questionQuery.isPending}
          isError={questionQuery.isError}
          error={questionQuery.error}
          onRetry={() => void questionQuery.refetch()}
        >
          {questionQuery.data ? (
            <QuestionForm
              mode="edit"
              question={questionQuery.data}
              banks={banks}
              refreshQuestion={() => questionQuery.refetch()}
            />
          ) : null}
        </QueryState>
      ) : (
        <QueryState
          isLoading={banksQuery.isPending}
          isError={banksQuery.isError}
          error={banksQuery.error}
          isEmpty={
            !banksQuery.isPending &&
            !banksQuery.isError &&
            banks.length === 0
          }
          emptyTitle="暂无题库"
          emptyDescription="请先在题库页面创建题库，再创建题目。"
          onRetry={() => void banksQuery.refetch()}
        >
          <QuestionForm mode="create" banks={banks} />
        </QueryState>
      )}
    </div>
  )
}
