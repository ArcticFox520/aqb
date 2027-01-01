import { useEffect, useMemo, useState } from 'react'
import { zodResolver } from '@hookform/resolvers/zod'
import { useFieldArray, useForm, useWatch } from 'react-hook-form'
import { useNavigate } from 'react-router-dom'
import { toast } from 'sonner'
import { AqbClientError } from '@/lib/api-contract'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Textarea } from '@/components/ui/textarea'
import {
  contentErrorMessage,
  useCategories,
  useContentInvalidation,
  useKnowledgePoints,
  useTags,
} from '@/features/content/content-hooks'
import { useAqbClient } from '@/lib/client-context'
import { useDocuments } from '@/features/documents/content-hooks'
import type {
  Category,
  CreateQuestion,
  KnowledgePoint,
  KnowledgePointFilter,
  Question,
  QuestionBank,
  QuestionTag,
  UpdateQuestion,
} from '@/lib/contracts/content'
import type { Document } from '@/lib/contracts/documents'
import { QuestionAnswerFields } from './question-answer-fields'
import {
  defaultQuestionFormValues,
  firstFormErrorMessage,
  isChoiceType,
  parseSourcePageNumbers,
  questionFormSchema,
  questionFormValuesFromQuestion,
  type QuestionFormValues,
} from './question-form-schema'
import { QuestionTypeFields } from './question-type-fields'

const EMPTY_CATEGORIES: Category[] = []
const EMPTY_POINTS: KnowledgePoint[] = []
const EMPTY_TAGS: QuestionTag[] = []
const EMPTY_DOCUMENTS: Document[] = []

const selectClassName =
  'h-8 w-full rounded-lg border border-input bg-transparent px-2.5 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30'

interface QuestionFormProps {
  mode: 'create' | 'edit'
  question?: Question
  banks: QuestionBank[]
  refreshQuestion?: () => Promise<unknown> | void
}

export function QuestionForm({
  mode,
  question,
  banks,
  refreshQuestion,
}: QuestionFormProps) {
  const client = useAqbClient()
  const invalidate = useContentInvalidation()
  const navigate = useNavigate()
  const [serverError, setServerError] = useState<string | null>(null)

  const initialValues =
    mode === 'edit' && question !== undefined
      ? questionFormValuesFromQuestion(question)
      : defaultQuestionFormValues(banks[0]?.id ?? '')

  const form = useForm<QuestionFormValues>({
    resolver: zodResolver(questionFormSchema),
    defaultValues: initialValues,
  })
  const {
    register,
    handleSubmit,
    setValue,
    setError,
    clearErrors,
    reset,
    control,
    formState: { errors, isSubmitting },
  } = form

  useEffect(() => {
    if (mode === 'edit' && question !== undefined) {
      reset(questionFormValuesFromQuestion(question))
    }
  }, [mode, question, reset])

  const watchedBankId = useWatch({ control, name: 'bank_id' })
  const selectedBankId =
    mode === 'edit' ? (question?.bank_id ?? '') : (watchedBankId ?? '')
  const selectedKpIds =
    useWatch({ control, name: 'knowledge_point_ids' }) ?? []
  const selectedPrimaryId =
    useWatch({ control, name: 'primary_knowledge_point_id' }) ?? ''
  const selectedTagIds = useWatch({ control, name: 'tag_ids' }) ?? []
  const selectedSourceDocumentId =
    useWatch({ control, name: 'source_document_id' }) ?? ''

  const categoriesQuery = useCategories(selectedBankId || undefined)
  const categories = categoriesQuery.data?.items ?? EMPTY_CATEGORIES
  const knowledgeFilter = useMemo<KnowledgePointFilter>(
    () => ({
      bank_id: selectedBankId || undefined,
      status: 'active',
      include_deleted: false,
    }),
    [selectedBankId],
  )
  const pointsQuery = useKnowledgePoints(
    knowledgeFilter,
    selectedBankId !== '',
  )
  const points = pointsQuery.data?.items ?? EMPTY_POINTS
  const tagsQuery = useTags()
  const tags = tagsQuery.data?.items ?? EMPTY_TAGS
  const documentsQuery = useDocuments(
    { page: 1, page_size: 100 },
    mode === 'create',
  )
  const documents = documentsQuery.data?.items ?? EMPTY_DOCUMENTS
  const selectedSourceDocument = documents.find(
    (document) => document.id === selectedSourceDocumentId,
  )

  const kpOptions = useMemo(() => {
    const options = new Map<string, string>()
    for (const point of points) {
      options.set(point.id, point.name)
    }
    for (const point of question?.knowledge_points ?? []) {
      if (!options.has(point.id)) {
        options.set(point.id, point.name)
      }
    }
    return Array.from(options, ([id, name]) => ({ id, name }))
  }, [points, question])

  const tagOptions = useMemo(() => {
    const options = new Map<string, string>()
    for (const tag of tags) {
      options.set(tag.id, tag.name)
    }
    for (const tag of question?.tags ?? []) {
      if (!options.has(tag.id)) {
        options.set(tag.id, tag.name)
      }
    }
    return Array.from(options, ([id, name]) => ({ id, name }))
  }, [tags, question])

  const {
    fields: rubricFields,
    append: appendRubric,
    remove: removeRubric,
  } = useFieldArray({ control, name: 'scoring_rubric' })

  const bankRegistration = register('bank_id')
  const sourceDocumentRegistration = register('source_document_id')
  const sourcePageNumbersRegistration = register('source_page_numbers')
  const bankName =
    banks.find((bank) => bank.id === question?.bank_id)?.name ??
    question?.bank_id ??
    ''

  function bankChanged(value: string) {
    void value
    setValue('category_id', '', { shouldDirty: true })
    setValue('knowledge_point_ids', [], { shouldDirty: true })
    setValue('primary_knowledge_point_id', '', { shouldDirty: true })
  }

  function toggleKnowledgePoint(id: string, checked: boolean) {
    const next = checked
      ? Array.from(new Set([...selectedKpIds, id]))
      : selectedKpIds.filter((pointId) => pointId !== id)
    setValue('knowledge_point_ids', next, { shouldDirty: true })
    if (selectedPrimaryId !== '' && !next.includes(selectedPrimaryId)) {
      setValue('primary_knowledge_point_id', '', { shouldDirty: true })
    }
  }

  function toggleTag(id: string, checked: boolean) {
    const next = checked
      ? Array.from(new Set([...selectedTagIds, id]))
      : selectedTagIds.filter((tagId) => tagId !== id)
    setValue('tag_ids', next, { shouldDirty: true })
  }

  const submit = handleSubmit(async (values) => {
    setServerError(null)
    let sourceDocumentId: string | null = null
    let sourcePageNumbers: number[] = []
    let sourceExcerpt: string | null = null
    if (mode === 'create' && values.source_document_id !== '') {
      sourceDocumentId = values.source_document_id
      sourcePageNumbers = parseSourcePageNumbers(values.source_page_numbers)
      const sourceDocument = documents.find(
        (document) => document.id === sourceDocumentId,
      )
      if (
        sourceDocument !== undefined &&
        sourcePageNumbers.some(
          (page) => page < 1 || page > sourceDocument.page_count,
        )
      ) {
        setError('source_page_numbers', {
          type: 'manual',
          message: '来源页码必须在来源资料的页数范围内',
        })
        return
      }
      sourceExcerpt =
        values.source_excerpt.trim() === ''
          ? null
          : values.source_excerpt.trim()
    }
    const choice = isChoiceType(values.question_type)
    const options = choice
      ? values.options.map((option) => ({
          key: option.key.trim(),
          text: option.text.trim(),
        }))
      : []
    const validOptionKeys = new Set(options.map((option) => option.key))

    let answerJson: unknown | null = null
    if (values.question_type === 'single_choice') {
      answerJson = values.single_answer.trim()
    } else if (values.question_type === 'multiple_choice') {
      answerJson = values.multiple_answers.filter((answer) =>
        validOptionKeys.has(answer),
      )
    } else if (values.question_type === 'true_false') {
      answerJson = values.true_false_answer === 'true'
    } else if (values.question_type === 'fill_blank') {
      const fillAnswers = values.fill_blank_answers
        .map((answer) => answer.trim())
        .filter((answer) => answer !== '')
      answerJson = fillAnswers.length > 0 ? fillAnswers : null
    }

    const referenceAnswer =
      values.reference_answer.trim() === ''
        ? null
        : values.reference_answer.trim()
    const explanation =
      values.explanation.trim() === '' ? null : values.explanation.trim()
    const categoryId =
      values.category_id === '' ? null : values.category_id
    const primaryId =
      values.primary_knowledge_point_id === ''
        ? null
        : values.primary_knowledge_point_id
    const rubric = values.scoring_rubric.map((point) => ({
      point: point.point.trim(),
      score: Number(point.score),
      description:
        point.description.trim() === '' ? null : point.description.trim(),
    }))

    try {
      if (mode === 'create') {
        const request: CreateQuestion = {
          bank_id: values.bank_id,
          category_id: categoryId,
          type: values.question_type,
          stem: values.stem.trim(),
          options,
          answer_json: answerJson,
          reference_answer: referenceAnswer,
          explanation,
          difficulty: values.difficulty,
          default_score: Number(values.default_score),
          scoring_rubric: rubric,
          knowledge_point_ids: values.knowledge_point_ids,
          primary_knowledge_point_id: primaryId,
          tag_ids: values.tag_ids,
          source_document_id: sourceDocumentId,
          source_page_numbers: sourcePageNumbers,
          source_excerpt: sourceExcerpt,
        }
        const created = await client.questions.create(request)
        await invalidate.questions()
        toast.success('题目已创建')
        navigate(`/questions/${created.id}`)
      } else if (question !== undefined) {
        const request: UpdateQuestion = {
          expected_revision: question.revision,
          category_id: categoryId,
          type: values.question_type,
          stem: values.stem.trim(),
          options,
          answer_json: answerJson,
          reference_answer: referenceAnswer,
          explanation,
          difficulty: values.difficulty,
          default_score: Number(values.default_score),
          scoring_rubric: rubric,
          knowledge_point_ids: values.knowledge_point_ids,
          primary_knowledge_point_id: primaryId,
          tag_ids: values.tag_ids,
        }
        await client.questions.update(question.id, request)
        await invalidate.questions()
        toast.success('题目已更新')
        navigate(`/questions/${question.id}`)
      }
    } catch (error) {
      const message = contentErrorMessage(error)
      setServerError(message)
      toast.error(message)
      if (
        mode === 'edit' &&
        error instanceof AqbClientError &&
        (error.code === 40901 || error.status === 409)
      ) {
        await refreshQuestion?.()
      }
    }
  })

  return (
    <form
      className="flex flex-col gap-4 rounded-xl border bg-card p-4 md:p-6"
      onSubmit={submit}
    >
      <div className="grid gap-3 md:grid-cols-2">
        {mode === 'create' ? (
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="question-bank">题库</Label>
            <select
              id="question-bank"
              className={selectClassName}
              {...bankRegistration}
              onChange={(event) => {
                bankRegistration.onChange(event)
                bankChanged(event.target.value)
              }}
            >
              {banks.map((bank) => (
                <option key={bank.id} value={bank.id}>
                  {bank.name}
                </option>
              ))}
            </select>
          </div>
        ) : (
          <div className="flex flex-col gap-1.5">
            <Label>题库</Label>
            <p className="flex h-8 items-center text-sm">{bankName}</p>
          </div>
        )}
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="question-category">分类</Label>
          <select
            id="question-category"
            className={selectClassName}
            {...register('category_id')}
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

      {mode === 'create' ? (
        <section className="flex flex-col gap-2 rounded-lg border bg-muted/20 p-3">
          <h3 className="text-sm font-medium">来源（可选）</h3>
          <div className="grid gap-3 md:grid-cols-2">
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="question-source-document">来源资料</Label>
              <select
                id="question-source-document"
                className={selectClassName}
                {...sourceDocumentRegistration}
                onChange={(event) => {
                  sourceDocumentRegistration.onChange(event)
                  clearErrors('source_page_numbers')
                  setValue('source_page_numbers', '', {
                    shouldDirty: true,
                  })
                  setValue('source_excerpt', '', { shouldDirty: true })
                }}
              >
                <option value="">无来源资料</option>
                {documents.map((document) => (
                  <option key={document.id} value={document.id}>
                    {document.title}（{document.page_count} 页）
                  </option>
                ))}
              </select>
              {selectedSourceDocument ? (
                <p className="text-xs text-muted-foreground">
                  该资料共 {selectedSourceDocument.page_count} 页
                </p>
              ) : selectedSourceDocumentId !== '' ? (
                <p className="text-xs text-muted-foreground">
                  资料信息加载中或不可用
                </p>
              ) : null}
            </div>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="question-source-pages">来源页码</Label>
              <Input
                id="question-source-pages"
                placeholder="如 1, 3 5"
                disabled={selectedSourceDocumentId === ''}
                {...sourcePageNumbersRegistration}
                onChange={(event) => {
                  sourcePageNumbersRegistration.onChange(event)
                  clearErrors('source_page_numbers')
                }}
              />
              {firstFormErrorMessage(errors.source_page_numbers) ? (
                <p className="text-xs text-destructive">
                  {firstFormErrorMessage(errors.source_page_numbers)}
                </p>
              ) : null}
            </div>
          </div>
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="question-source-excerpt">来源摘录</Label>
            <Textarea
              id="question-source-excerpt"
              disabled={selectedSourceDocumentId === ''}
              rows={2}
              {...register('source_excerpt')}
            />
          </div>
          <p className="text-xs text-muted-foreground">
            页码使用逗号或空格分隔，必须是资料页数范围内的正整数。
          </p>
        </section>
      ) : null}

      <QuestionTypeFields form={form} />
      <QuestionAnswerFields form={form} />

      <section className="flex flex-col gap-2">
        <h3 className="text-sm font-medium">知识点</h3>
        {kpOptions.length === 0 ? (
          <p className="text-sm text-muted-foreground">
            当前题库暂无启用知识点。
          </p>
        ) : (
          <div className="flex flex-wrap gap-3">
            {kpOptions.map((point) => (
              <label
                key={point.id}
                className="flex items-center gap-1.5 text-sm"
              >
                <input
                  type="checkbox"
                  className="size-4"
                  aria-label={`选择知识点 ${point.name}`}
                  checked={selectedKpIds.includes(point.id)}
                  onChange={(event) =>
                    toggleKnowledgePoint(point.id, event.target.checked)
                  }
                />
                <span>{point.name}</span>
              </label>
            ))}
          </div>
        )}
        <div className="flex flex-col gap-1.5 md:max-w-sm">
          <Label htmlFor="question-primary-knowledge">主知识点</Label>
          <select
            id="question-primary-knowledge"
            className={selectClassName}
            value={selectedPrimaryId}
            onChange={(event) =>
              setValue(
                'primary_knowledge_point_id',
                event.target.value,
                { shouldDirty: true },
              )
            }
          >
            <option value="">（无）</option>
            {selectedKpIds.map((id) => {
              const name =
                kpOptions.find((point) => point.id === id)?.name ?? id
              return (
                <option key={id} value={id}>
                  {name}
                </option>
              )
            })}
          </select>
          {firstFormErrorMessage(errors.primary_knowledge_point_id) ? (
            <p className="text-xs text-destructive">
              {firstFormErrorMessage(errors.primary_knowledge_point_id)}
            </p>
          ) : null}
        </div>
      </section>

      <section className="flex flex-col gap-2">
        <h3 className="text-sm font-medium">标签</h3>
        {tagOptions.length === 0 ? (
          <p className="text-sm text-muted-foreground">暂无标签。</p>
        ) : (
          <div className="flex flex-wrap gap-3">
            {tagOptions.map((tag) => (
              <label
                key={tag.id}
                className="flex items-center gap-1.5 text-sm"
              >
                <input
                  type="checkbox"
                  className="size-4"
                  aria-label={`选择标签 ${tag.name}`}
                  checked={selectedTagIds.includes(tag.id)}
                  onChange={(event) =>
                    toggleTag(tag.id, event.target.checked)
                  }
                />
                <span>{tag.name}</span>
              </label>
            ))}
          </div>
        )}
      </section>

      <section className="flex flex-col gap-2">
        <div className="flex items-center justify-between gap-2">
          <h3 className="text-sm font-medium">评分标准</h3>
          <Button
            type="button"
            size="sm"
            variant="outline"
            onClick={() =>
              appendRubric({ point: '', score: '0', description: '' })
            }
          >
            添加评分点
          </Button>
        </div>
        {rubricFields.map((field, index) => (
          <div key={field.id} className="flex flex-wrap items-center gap-2">
            <Input
              aria-label={`评分点 ${index + 1} 要点`}
              placeholder="要点"
              {...register(`scoring_rubric.${index}.point`)}
            />
            <Input
              aria-label={`评分点 ${index + 1} 分数`}
              className="w-24"
              type="number"
              step="0.01"
              {...register(`scoring_rubric.${index}.score`)}
            />
            <Input
              aria-label={`评分点 ${index + 1} 说明`}
              placeholder="说明"
              {...register(`scoring_rubric.${index}.description`)}
            />
            <Button
              type="button"
              size="sm"
              variant="outline"
              aria-label={`删除评分点 ${index + 1}`}
              onClick={() => removeRubric(index)}
            >
              删除
            </Button>
          </div>
        ))}
        {firstFormErrorMessage(errors.scoring_rubric) ? (
          <p className="text-xs text-destructive">
            {firstFormErrorMessage(errors.scoring_rubric)}
          </p>
        ) : null}
      </section>

      {mode === 'edit' && question !== undefined ? (
        <section className="flex flex-col gap-1 rounded-lg border bg-muted/20 p-3 text-sm">
          <h3 className="font-medium">来源（只读）</h3>
          <p className="text-muted-foreground">
            {question.source.snapshot
              ? `来源资料：${question.source.snapshot.title}（${question.source.snapshot.original_filename}）`
              : question.source.document_id
                ? `来源资料：${question.source.document_id}（快照缺失）`
                : '无来源资料'}
          </p>
          {question.source.page_numbers.length > 0 ? (
            <p className="text-muted-foreground">
              来源页码：{question.source.page_numbers.join(', ')}
            </p>
          ) : null}
          {question.source.excerpt ? (
            <p className="text-muted-foreground">
              来源摘录：{question.source.excerpt}
            </p>
          ) : null}
          <p className="text-xs text-muted-foreground">
            编辑模式来源只读，不提供资料选择器。
          </p>
        </section>
      ) : null}

      {serverError ? (
        <p role="alert" className="text-sm text-destructive">
          {serverError}
        </p>
      ) : null}
      <div className="flex flex-wrap justify-end gap-2">
        <Button
          type="button"
          variant="outline"
          onClick={() => navigate(-1)}
        >
          取消
        </Button>
        <Button type="submit" disabled={isSubmitting}>
          {isSubmitting ? '保存中…' : '保存'}
        </Button>
      </div>
    </form>
  )
}
