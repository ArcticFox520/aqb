import { z } from 'zod'
import type {
  Difficulty,
  Question,
  QuestionType,
} from '@/lib/contracts/content'

const optionSchema = z.object({
  key: z.string(),
  text: z.string(),
})

const rubricSchema = z.object({
  point: z.string(),
  score: z.string(),
  description: z.string(),
})

export const questionFormSchema = z
  .object({
    bank_id: z.string().min(1, '请选择题库'),
    category_id: z.string(),
    question_type: z.enum([
      'single_choice',
      'multiple_choice',
      'true_false',
      'fill_blank',
      'short_answer',
      'calculation',
      'comprehensive',
    ]),
    stem: z.string().trim().min(1, '题干不能为空'),
    options: z.array(optionSchema),
    single_answer: z.string(),
    multiple_answers: z.array(z.string()),
    true_false_answer: z.enum(['true', 'false']),
    fill_blank_answers: z.array(z.string()),
    reference_answer: z.string(),
    explanation: z.string(),
    difficulty: z.enum(['easy', 'medium', 'hard']),
    default_score: z.string(),
    scoring_rubric: z.array(rubricSchema),
    knowledge_point_ids: z.array(z.string()),
    primary_knowledge_point_id: z.string(),
    tag_ids: z.array(z.string()),
    source_document_id: z.string(),
    source_page_numbers: z.string(),
    source_excerpt: z.string(),
  })
  .superRefine((values, context) => {
    const type = values.question_type
    const isChoice =
      type === 'single_choice' || type === 'multiple_choice'
    const isSubjective =
      type === 'short_answer' ||
      type === 'calculation' ||
      type === 'comprehensive'

    if (isChoice) {
      if (values.options.length < 2) {
        context.addIssue({
          code: 'custom',
          path: ['options'],
          message: '选择题至少需要两个选项',
        })
      }
      const keys = new Set<string>()
      for (const option of values.options) {
        const key = option.key.trim()
        const text = option.text.trim()
        if (key === '' || text === '') {
          context.addIssue({
            code: 'custom',
            path: ['options'],
            message: '选项 key 和文本不能为空',
          })
        }
        if (key !== '') {
          if (keys.has(key)) {
            context.addIssue({
              code: 'custom',
              path: ['options'],
              message: '选项 key 不能重复',
            })
          }
          keys.add(key)
        }
      }
      if (type === 'single_choice') {
        if (
          values.single_answer.trim() === '' ||
          !keys.has(values.single_answer.trim())
        ) {
          context.addIssue({
            code: 'custom',
            path: ['single_answer'],
            message: '请选择正确答案',
          })
        }
      } else {
        const validAnswers = values.multiple_answers.filter((answer) =>
          keys.has(answer),
        )
        if (validAnswers.length === 0) {
          context.addIssue({
            code: 'custom',
            path: ['multiple_answers'],
            message: '多选题至少选择一个答案',
          })
        }
      }
    } else if (type === 'fill_blank') {
      const answers = values.fill_blank_answers
        .map((answer) => answer.trim())
        .filter((answer) => answer !== '')
      if (answers.length === 0 && values.reference_answer.trim() === '') {
        context.addIssue({
          code: 'custom',
          path: ['fill_blank_answers'],
          message: '填空题至少填写一个答案或参考答案',
        })
      }
    } else if (isSubjective) {
      if (values.reference_answer.trim() === '') {
        context.addIssue({
          code: 'custom',
          path: ['reference_answer'],
          message: '主观题必须填写参考答案',
        })
      }
    }

    const score = Number(values.default_score)
    if (!Number.isFinite(score) || score <= 0) {
      context.addIssue({
        code: 'custom',
        path: ['default_score'],
        message: '分值必须大于 0',
      })
    }

    values.scoring_rubric.forEach((point, index) => {
      if (point.point.trim() === '') {
        context.addIssue({
          code: 'custom',
          path: ['scoring_rubric', index, 'point'],
          message: '评分点要点不能为空',
        })
      }
      const pointScore = Number(point.score)
      if (!Number.isFinite(pointScore) || pointScore < 0) {
        context.addIssue({
          code: 'custom',
          path: ['scoring_rubric', index, 'score'],
          message: '评分点分数不能小于 0',
        })
      }
    })

    if (
      values.primary_knowledge_point_id !== '' &&
      !values.knowledge_point_ids.includes(values.primary_knowledge_point_id)
    ) {
      context.addIssue({
        code: 'custom',
        path: ['primary_knowledge_point_id'],
        message: '主知识点必须在已选知识点中',
      })
    }

    if (values.source_page_numbers.trim() !== '') {
      const tokens = values.source_page_numbers
        .trim()
        .split(/[\s,，]+/)
        .filter((token) => token !== '')
      if (tokens.some((token) => !/^[1-9]\d*$/.test(token))) {
        context.addIssue({
          code: 'custom',
          path: ['source_page_numbers'],
          message: '来源页码必须是正整数，用逗号或空格分隔',
        })
      }
    }
  })

export type QuestionFormValues = z.infer<typeof questionFormSchema>

export const DEFAULT_OPTIONS = [
  { key: 'A', text: '' },
  { key: 'B', text: '' },
]

export function isChoiceType(type: QuestionType): boolean {
  return type === 'single_choice' || type === 'multiple_choice'
}

export function isSubjectiveType(type: QuestionType): boolean {
  return (
    type === 'short_answer' ||
    type === 'calculation' ||
    type === 'comprehensive'
  )
}

export function defaultQuestionFormValues(
  bankId: string,
): QuestionFormValues {
  return {
    bank_id: bankId,
    category_id: '',
    question_type: 'single_choice',
    stem: '',
    options: DEFAULT_OPTIONS.map((option) => ({ ...option })),
    single_answer: '',
    multiple_answers: [],
    true_false_answer: 'true',
    fill_blank_answers: [''],
    reference_answer: '',
    explanation: '',
    difficulty: 'medium',
    default_score: '1',
    scoring_rubric: [],
    knowledge_point_ids: [],
    primary_knowledge_point_id: '',
    tag_ids: [],
    source_document_id: '',
    source_page_numbers: '',
    source_excerpt: '',
  }
}

function stringArray(value: unknown): string[] {
  return Array.isArray(value)
    ? value.filter((item): item is string => typeof item === 'string')
    : []
}

export function questionFormValuesFromQuestion(
  question: Question,
): QuestionFormValues {
  const choice = isChoiceType(question.type)
  return {
    bank_id: question.bank_id,
    category_id: question.category_id ?? '',
    question_type: question.type,
    stem: question.stem,
    options:
      choice && question.options.length > 0
        ? question.options.map((option) => ({
            key: option.key,
            text: option.text,
          }))
        : choice
          ? DEFAULT_OPTIONS.map((option) => ({ ...option }))
          : [],
    single_answer:
      question.type === 'single_choice' &&
      typeof question.answer_json === 'string'
        ? question.answer_json
        : '',
    multiple_answers:
      question.type === 'multiple_choice'
        ? stringArray(question.answer_json)
        : [],
    true_false_answer:
      typeof question.answer_json === 'boolean'
        ? question.answer_json
          ? 'true'
          : 'false'
        : 'true',
    fill_blank_answers:
      question.type === 'fill_blank'
        ? stringArray(question.answer_json)
        : [''],
    reference_answer: question.reference_answer ?? '',
    explanation: question.explanation ?? '',
    difficulty: question.difficulty,
    default_score: String(question.default_score),
    scoring_rubric: question.scoring_rubric.map((point) => ({
      point: point.point,
      score: String(point.score),
      description: point.description ?? '',
    })),
    knowledge_point_ids: question.knowledge_points.map((point) => point.id),
    primary_knowledge_point_id:
      question.knowledge_points.find((point) => point.is_primary)?.id ?? '',
    tag_ids: question.tags.map((tag) => tag.id),
    source_document_id: question.source.document_id ?? '',
    source_page_numbers: question.source.page_numbers.join(', '),
    source_excerpt: question.source.excerpt ?? '',
  }
}

export function parseSourcePageNumbers(raw: string): number[] {
  const tokens = raw
    .split(/[\s,，]+/)
    .map((token) => token.trim())
    .filter((token) => token !== '')
  return Array.from(
    new Set(
      tokens
        .map((token) => Number(token))
        .filter((value) => Number.isInteger(value) && value > 0),
    ),
  ).sort((left, right) => left - right)
}

export function firstFormErrorMessage(errors: unknown): string | null {
  if (typeof errors === 'object' && errors !== null) {
    if ('message' in errors) {
      const message = (errors as { message?: unknown }).message
      if (typeof message === 'string' && message !== '') {
        return message
      }
    }
    for (const value of Object.values(errors as Record<string, unknown>)) {
      const message = firstFormErrorMessage(value)
      if (message !== null) {
        return message
      }
    }
  }
  return null
}

export const QUESTION_TYPE_LABELS: Record<QuestionType, string> = {
  single_choice: '单选题',
  multiple_choice: '多选题',
  true_false: '判断题',
  fill_blank: '填空题',
  short_answer: '简答题',
  calculation: '计算题',
  comprehensive: '综合题',
}

export const DIFFICULTY_LABELS: Record<Difficulty, string> = {
  easy: '简单',
  medium: '中等',
  hard: '困难',
}
