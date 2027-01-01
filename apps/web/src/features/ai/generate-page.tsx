import { useMemo, useState } from 'react'
import { Link, useNavigate, useSearchParams } from 'react-router-dom'
import { toast } from 'sonner'
import { Button, buttonVariants } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { QueryState } from '@/components/query-state'
import { Textarea } from '@/components/ui/textarea'
import {
  contentErrorMessage,
  useCategories,
  useKnowledgePoints,
  useQuestionBanks,
} from '@/features/content/content-hooks'
import { useDocuments } from '@/features/documents/content-hooks'
import {
  DIFFICULTY_LABELS,
  QUESTION_TYPE_LABELS,
} from '@/features/questions/question-form-schema'
import type {
  Difficulty,
  QuestionBank,
  QuestionType,
} from '@/lib/contracts/content'
import type { Document } from '@/lib/contracts/documents'
import {
  useBindings,
  useCreateGeneration,
  useCreateKnowledgeExtraction,
} from './content-hooks'

const ALL_TYPES: QuestionType[] = [
  'single_choice',
  'multiple_choice',
  'true_false',
  'fill_blank',
  'short_answer',
  'calculation',
  'comprehensive',
]

const DEFAULT_TYPES: QuestionType[] = [
  'single_choice',
  'multiple_choice',
  'true_false',
  'short_answer',
]

const selectClassName =
  'h-8 w-full rounded-lg border border-input bg-transparent px-2.5 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 disabled:cursor-not-allowed disabled:opacity-50 dark:bg-input/30'

function parseOptionalPositiveInteger(
  raw: string,
  label: string,
): number | null {
  const trimmed = raw.trim()
  if (trimmed === '') {
    return null
  }
  const value = Number(trimmed)
  if (!Number.isInteger(value) || value <= 0) {
    throw new Error(`${label}必须是正整数`)
  }
  return value
}

function modelOptionsLabel(modelName: string, displayName: string | null) {
  return displayName ? `${displayName}（${modelName}）` : modelName
}

interface GenerationFormProps {
  banks: QuestionBank[]
  documents: Document[]
  initialDocumentId: string
}

function GenerationForm({
  banks,
  documents,
  initialDocumentId,
}: GenerationFormProps) {
  const navigate = useNavigate()
  const createMutation = useCreateGeneration()
  const bindingsQuery = useBindings()
  const models = bindingsQuery.data?.models ?? []
  const [bankId, setBankId] = useState('')
  const [documentId, setDocumentId] = useState(initialDocumentId)
  const [knowledgePointIds, setKnowledgePointIds] = useState<string[]>([])
  const [categoryId, setCategoryId] = useState('')
  const [count, setCount] = useState('10')
  const [questionTypes, setQuestionTypes] =
    useState<QuestionType[]>(DEFAULT_TYPES)
  const [difficulty, setDifficulty] = useState<Difficulty>('medium')
  const [modelId, setModelId] = useState('')
  const [instructions, setInstructions] = useState('')
  const [autoExtractKnowledge, setAutoExtractKnowledge] = useState(true)
  const [error, setError] = useState<string | null>(null)

  const selectedDocument = documents.find(
    (document) => document.id === documentId,
  )
  const effectiveBankId =
    bankId || selectedDocument?.bank_id || banks[0]?.id || ''
  const categoriesQuery = useCategories(effectiveBankId || undefined)
  const categories = categoriesQuery.data?.items ?? []
  const knowledgeFilter = useMemo(
    () => ({
      bank_id: effectiveBankId || undefined,
      status: 'active' as const,
      include_deleted: false,
    }),
    [effectiveBankId],
  )
  const pointsQuery = useKnowledgePoints(
    knowledgeFilter,
    effectiveBankId !== '',
  )
  const points = pointsQuery.data?.items ?? []
  const pending = createMutation.isPending

  function toggleKnowledgePoint(id: string, checked: boolean) {
    setKnowledgePointIds((previous) =>
      checked
        ? Array.from(new Set([...previous, id]))
        : previous.filter((pointId) => pointId !== id),
    )
  }

  function toggleQuestionType(type: QuestionType, checked: boolean) {
    setQuestionTypes((previous) =>
      checked
        ? Array.from(new Set([...previous, type]))
        : previous.filter((candidate) => candidate !== type),
    )
  }

  function documentChanged(value: string) {
    setDocumentId(value)
    if (value === '' || bankId !== '') {
      return
    }
    const document = documents.find((candidate) => candidate.id === value)
    if (document?.bank_id) {
      if (effectiveBankId !== document.bank_id) {
        setKnowledgePointIds([])
        setCategoryId('')
      }
      setBankId(document.bank_id)
    }
  }

  async function submit() {
    setError(null)
    if (effectiveBankId === '') {
      setError('请选择题库')
      return
    }
    if (documentId === '' && knowledgePointIds.length === 0) {
      setError('至少需要选择资料或知识点')
      return
    }
    const countValue = Number(count)
    if (
      !Number.isInteger(countValue) ||
      countValue < 1 ||
      countValue > 50
    ) {
      setError('生成数量必须在 1 到 50 之间')
      return
    }
    if (questionTypes.length === 0) {
      setError('至少选择题型')
      return
    }
    const orderedTypes = ALL_TYPES.filter((type) =>
      questionTypes.includes(type),
    )
    try {
      const result = await createMutation.mutateAsync({
        bank_id: effectiveBankId,
        document_id: documentId === '' ? null : documentId,
        knowledge_point_ids: knowledgePointIds,
        category_id: categoryId === '' ? null : categoryId,
        count: countValue,
        question_types: orderedTypes,
        difficulty,
        model_id: modelId === '' ? null : modelId,
        instructions: instructions.trim() === '' ? null : instructions.trim(),
        auto_extract_knowledge: autoExtractKnowledge,
      })
      toast.success(
        result.created ? '生成任务已创建' : '已存在相同生成任务',
      )
      navigate(`/generations/${result.generation_id}`)
    } catch (caught) {
      const message = contentErrorMessage(caught)
      setError(message)
      toast.error(message)
    }
  }

  return (
    <form
      aria-label="题目生成表单"
      noValidate
      className="flex flex-col gap-4 rounded-xl border bg-card p-4"
      onSubmit={(event) => {
        event.preventDefault()
        void submit()
      }}
    >
      <div className="grid gap-3 md:grid-cols-2">
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="generate-bank">题库</Label>
          <select
            id="generate-bank"
            className={selectClassName}
            value={effectiveBankId}
            onChange={(event) => {
              setBankId(event.target.value)
              setCategoryId('')
              setKnowledgePointIds([])
            }}
          >
            <option value="">请选择题库</option>
            {banks.map((bank) => (
              <option key={bank.id} value={bank.id}>
                {bank.name}
              </option>
            ))}
          </select>
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="generate-category">分类</Label>
          <select
            id="generate-category"
            className={selectClassName}
            value={categoryId}
            onChange={(event) => setCategoryId(event.target.value)}
          >
            <option value="">未分类</option>
            {categories.map((category) => (
              <option key={category.id} value={category.id}>
                {category.name}
              </option>
            ))}
          </select>
        </div>
      </div>

      <div className="flex flex-col gap-1.5">
        <Label htmlFor="generate-document">资料</Label>
        <select
          id="generate-document"
          className={selectClassName}
          value={documentId}
          onChange={(event) => documentChanged(event.target.value)}
        >
          <option value="">不使用资料</option>
          {documents.map((document) => (
            <option key={document.id} value={document.id}>
              {document.title}（{document.page_count} 页）
            </option>
          ))}
          {documentId !== '' &&
          !documents.some((document) => document.id === documentId) ? (
            <option value={documentId}>{documentId}</option>
          ) : null}
        </select>
        <p className="text-xs text-muted-foreground">
          可从资料或知识点任选其一，也可同时提供；资料必须已成功解析。
        </p>
      </div>

      <section className="flex flex-col gap-2">
        <h2 className="text-sm font-medium">知识点</h2>
        {effectiveBankId !== '' && pointsQuery.isError ? (
          <p className="text-sm text-destructive">知识点加载失败</p>
        ) : points.length === 0 ? (
          <p className="text-sm text-muted-foreground">
            当前题库暂无启用知识点。
          </p>
        ) : (
          <div className="flex flex-wrap gap-3">
            {points.map((point) => (
              <label
                key={point.id}
                className="flex items-center gap-1.5 text-sm"
              >
                <input
                  type="checkbox"
                  className="size-4"
                  aria-label={`选择知识点 ${point.name}`}
                  checked={knowledgePointIds.includes(point.id)}
                  onChange={(event) =>
                    toggleKnowledgePoint(point.id, event.target.checked)
                  }
                />
                <span>{point.name}</span>
              </label>
            ))}
          </div>
        )}
      </section>

      <div className="grid gap-3 md:grid-cols-3">
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="generate-count">数量（1-50）</Label>
          <Input
            id="generate-count"
            type="number"
            min={1}
            max={50}
            step="1"
            value={count}
            onChange={(event) => setCount(event.target.value)}
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="generate-difficulty">难度</Label>
          <select
            id="generate-difficulty"
            className={selectClassName}
            value={difficulty}
            onChange={(event) =>
              setDifficulty(event.target.value as Difficulty)
            }
          >
            {(['easy', 'medium', 'hard'] as Difficulty[]).map((value) => (
              <option key={value} value={value}>
                {DIFFICULTY_LABELS[value]}
              </option>
            ))}
          </select>
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="generate-model">模型覆盖</Label>
          <select
            id="generate-model"
            className={selectClassName}
            value={modelId}
            onChange={(event) => setModelId(event.target.value)}
          >
            <option value="">使用用途绑定</option>
            {models.map((model) => (
              <option key={model.id} value={model.id}>
                {modelOptionsLabel(model.model_name, model.display_name)}
              </option>
            ))}
          </select>
        </div>
      </div>

      <fieldset className="flex flex-col gap-2">
        <legend className="text-sm font-medium">题型</legend>
        <div className="flex flex-wrap gap-3">
          {ALL_TYPES.map((type) => {
            const label = QUESTION_TYPE_LABELS[type]
            return (
              <label
                key={type}
                className="flex items-center gap-1.5 text-sm"
              >
                <input
                  type="checkbox"
                  className="size-4"
                  aria-label={`题型 ${label}`}
                  checked={questionTypes.includes(type)}
                  onChange={(event) =>
                    toggleQuestionType(type, event.target.checked)
                  }
                />
                <span>{label}</span>
              </label>
            )
          })}
        </div>
      </fieldset>

      <div className="flex flex-col gap-1.5">
        <Label htmlFor="generate-instructions">生成要求</Label>
        <Textarea
          id="generate-instructions"
          placeholder="可选的额外要求"
          value={instructions}
          onChange={(event) => setInstructions(event.target.value)}
        />
      </div>

      <label className="flex items-center gap-2 text-sm">
        <input
          type="checkbox"
          className="size-4"
          aria-label="自动提取知识点"
          checked={autoExtractKnowledge}
          onChange={(event) =>
            setAutoExtractKnowledge(event.target.checked)
          }
        />
        自动提取知识点
      </label>

      {error ? (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      ) : null}
      <div className="flex justify-end">
        <Button type="submit" disabled={pending}>
          {pending ? '提交中…' : '开始生成'}
        </Button>
      </div>
    </form>
  )
}

interface ExtractionFormProps {
  banks: QuestionBank[]
  documents: Document[]
  initialDocumentId: string
}

function ExtractionForm({
  banks,
  documents,
  initialDocumentId,
}: ExtractionFormProps) {
  const navigate = useNavigate()
  const createMutation = useCreateKnowledgeExtraction()
  const bindingsQuery = useBindings()
  const models = bindingsQuery.data?.models ?? []
  const [bankId, setBankId] = useState('')
  const [documentId, setDocumentId] = useState(initialDocumentId)
  const [pageFrom, setPageFrom] = useState('')
  const [pageTo, setPageTo] = useState('')
  const [modelId, setModelId] = useState('')
  const [instructions, setInstructions] = useState('')
  const [error, setError] = useState<string | null>(null)
  const selectedDocument = documents.find(
    (document) => document.id === documentId,
  )
  const effectiveBankId =
    bankId || selectedDocument?.bank_id || banks[0]?.id || ''
  const pending = createMutation.isPending

  async function submit() {
    setError(null)
    if (effectiveBankId === '') {
      setError('请选择题库')
      return
    }
    if (documentId === '') {
      setError('请选择资料')
      return
    }
    let from: number | null
    let to: number | null
    try {
      from = parseOptionalPositiveInteger(pageFrom, '起始页')
      to = parseOptionalPositiveInteger(pageTo, '结束页')
    } catch (caught) {
      setError(contentErrorMessage(caught))
      return
    }
    if (from !== null && to !== null && from > to) {
      setError('起始页不能大于结束页')
      return
    }
    try {
      const result = await createMutation.mutateAsync({
        bank_id: effectiveBankId,
        document_id: documentId,
        page_from: from,
        page_to: to,
        model_id: modelId === '' ? null : modelId,
        instructions: instructions.trim() === '' ? null : instructions.trim(),
      })
      toast.success(
        result.created ? '知识点提取任务已创建' : '已存在相同提取任务',
      )
      navigate(`/generations/${result.generation_id}`)
    } catch (caught) {
      const message = contentErrorMessage(caught)
      setError(message)
      toast.error(message)
    }
  }

  return (
    <form
      aria-label="知识点提取表单"
      noValidate
      className="flex flex-col gap-4 rounded-xl border bg-card p-4"
      onSubmit={(event) => {
        event.preventDefault()
        void submit()
      }}
    >
      <div className="grid gap-3 md:grid-cols-2">
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="extract-bank">题库</Label>
          <select
            id="extract-bank"
            className={selectClassName}
            value={effectiveBankId}
            onChange={(event) => setBankId(event.target.value)}
          >
            <option value="">请选择题库</option>
            {banks.map((bank) => (
              <option key={bank.id} value={bank.id}>
                {bank.name}
              </option>
            ))}
          </select>
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="extract-document">资料</Label>
          <select
            id="extract-document"
            className={selectClassName}
            value={documentId}
            onChange={(event) => setDocumentId(event.target.value)}
          >
            <option value="">请选择资料</option>
            {documents.map((document) => (
              <option key={document.id} value={document.id}>
                {document.title}（{document.page_count} 页）
              </option>
            ))}
            {documentId !== '' &&
            !documents.some((document) => document.id === documentId) ? (
              <option value={documentId}>{documentId}</option>
            ) : null}
          </select>
        </div>
      </div>

      <div className="grid gap-3 md:grid-cols-3">
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="extract-page-from">起始页</Label>
          <Input
            id="extract-page-from"
            type="number"
            min={1}
            step="1"
            value={pageFrom}
            onChange={(event) => setPageFrom(event.target.value)}
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="extract-page-to">结束页</Label>
          <Input
            id="extract-page-to"
            type="number"
            min={1}
            step="1"
            value={pageTo}
            onChange={(event) => setPageTo(event.target.value)}
          />
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="extract-model">模型覆盖</Label>
          <select
            id="extract-model"
            className={selectClassName}
            value={modelId}
            onChange={(event) => setModelId(event.target.value)}
          >
            <option value="">使用用途绑定</option>
            {models.map((model) => (
              <option key={model.id} value={model.id}>
                {modelOptionsLabel(model.model_name, model.display_name)}
              </option>
            ))}
          </select>
        </div>
      </div>

      <div className="flex flex-col gap-1.5">
        <Label htmlFor="extract-instructions">提取要求</Label>
        <Textarea
          id="extract-instructions"
          placeholder="可选的额外要求"
          value={instructions}
          onChange={(event) => setInstructions(event.target.value)}
        />
      </div>

      {error ? (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      ) : null}
      <div className="flex justify-end">
        <Button type="submit" disabled={pending}>
          {pending ? '提交中…' : '开始提取'}
        </Button>
      </div>
    </form>
  )
}

export function GeneratePage() {
  const [searchParams] = useSearchParams()
  const mode = searchParams.get('mode')
  const taskType =
    mode === 'knowledge_extraction' || mode === 'extraction'
      ? 'knowledge_extraction'
      : 'question_generation'
  const documentId = searchParams.get('document_id') ?? ''
  const banksQuery = useQuestionBanks()
  const documentsQuery = useDocuments({ page: 1, page_size: 100 })
  const banks = banksQuery.data?.items ?? []
  const documents = documentsQuery.data?.items ?? []
  const documentQuery = documentId
    ? `document_id=${encodeURIComponent(documentId)}`
    : ''
  const questionHref = documentQuery
    ? `/generate?${documentQuery}`
    : '/generate'
  const extractionHref = `/generate?mode=extraction${documentQuery ? `&${documentQuery}` : ''}`

  return (
    <div className="mx-auto flex max-w-5xl flex-col gap-5">
      <header className="space-y-1">
        <p className="text-[11px] font-medium tracking-[0.22em] text-muted-foreground uppercase">
          Phase 4 · AI Generation
        </p>
        <h1 className="text-3xl font-semibold tracking-tight">AI 生成</h1>
        <p className="max-w-3xl text-sm leading-6 text-muted-foreground">
          创建题目生成任务（结果必须人工审核）或知识点提取任务。任务会持久化排队，可在生成记录中查看进度与结果。
        </p>
      </header>

      <div
        role="group"
        aria-label="任务类型"
        className="flex flex-wrap gap-2"
      >
        <Link
          to={questionHref}
          className={buttonVariants({
            size: 'sm',
            variant:
              taskType === 'question_generation' ? 'default' : 'outline',
          })}
        >
          生成题目
        </Link>
        <Link
          to={extractionHref}
          className={buttonVariants({
            size: 'sm',
            variant:
              taskType === 'knowledge_extraction' ? 'default' : 'outline',
          })}
        >
          提取知识点
        </Link>
        <Link
          to="/generations"
          className={buttonVariants({ size: 'sm', variant: 'ghost' })}
        >
          查看生成记录
        </Link>
      </div>

      {documentsQuery.isError ? (
        <p role="alert" className="text-sm text-destructive">
          资料列表加载失败
        </p>
      ) : null}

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
        emptyDescription="请先创建题库，再发起 AI 生成或知识点提取。"
        onRetry={() => void banksQuery.refetch()}
      >
        {taskType === 'knowledge_extraction' ? (
          <ExtractionForm
            key={`extraction-${documentId}`}
            banks={banks}
            documents={documents}
            initialDocumentId={documentId}
          />
        ) : (
          <GenerationForm
            key={`generation-${documentId}`}
            banks={banks}
            documents={documents}
            initialDocumentId={documentId}
          />
        )}
      </QueryState>
    </div>
  )
}
