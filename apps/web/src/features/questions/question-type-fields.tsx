import {
  useFieldArray,
  useWatch,
  type UseFormReturn,
} from 'react-hook-form'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Textarea } from '@/components/ui/textarea'
import type { QuestionType } from '@/lib/contracts/content'
import {
  DEFAULT_OPTIONS,
  firstFormErrorMessage,
  isChoiceType,
  QUESTION_TYPE_LABELS,
  type QuestionFormValues,
} from './question-form-schema'

const selectClassName =
  'h-8 w-full rounded-lg border border-input bg-transparent px-2.5 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30'

function nextOptionKey(options: Array<{ key: string; text: string }>): string {
  const used = new Set(
    options.map((option) => option.key.trim().toUpperCase()).filter(Boolean),
  )
  for (const letter of 'ABCDEFGHIJKLMNOPQRSTUVWXYZ') {
    if (!used.has(letter)) {
      return letter
    }
  }
  return `O${options.length + 1}`
}

export function QuestionTypeFields({
  form,
}: {
  form: UseFormReturn<QuestionFormValues>
}) {
  const {
    register,
    setValue,
    control,
    formState: { errors },
  } = form
  const questionType = useWatch({ control, name: 'question_type' })
  const options = useWatch({ control, name: 'options' }) ?? []
  const { fields, append, remove, replace } = useFieldArray({
    control,
    name: 'options',
  })

  function changeType(next: QuestionType) {
    setValue('question_type', next, { shouldDirty: true })
    replace(
      isChoiceType(next)
        ? DEFAULT_OPTIONS.map((option) => ({ ...option }))
        : [],
    )
    setValue('single_answer', '', { shouldDirty: true })
    setValue('multiple_answers', [], { shouldDirty: true })
    setValue('true_false_answer', 'true', { shouldDirty: true })
    setValue('fill_blank_answers', [''], { shouldDirty: true })
    setValue('reference_answer', '', { shouldDirty: true })
  }

  function removeOption(index: number) {
    const key = (options[index]?.key ?? '').trim()
    if (key !== '') {
      const singleAnswer = form.getValues('single_answer')
      if (singleAnswer.trim() === key) {
        setValue('single_answer', '', { shouldDirty: true })
      }
      const multipleAnswers = form.getValues('multiple_answers') ?? []
      const nextAnswers = multipleAnswers.filter(
        (answer) => answer.trim() !== key,
      )
      if (nextAnswers.length !== multipleAnswers.length) {
        setValue('multiple_answers', nextAnswers, { shouldDirty: true })
      }
    }
    remove(index)
  }

  return (
    <div className="flex flex-col gap-3">
      <div className="grid gap-3 md:grid-cols-2">
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="question-type">题型</Label>
          <select
            id="question-type"
            className={selectClassName}
            value={questionType}
            onChange={(event) =>
              changeType(event.target.value as QuestionType)
            }
          >
            {Object.entries(QUESTION_TYPE_LABELS).map(([value, label]) => (
              <option key={value} value={value}>
                {label}
              </option>
            ))}
          </select>
        </div>
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="question-difficulty">难度</Label>
          <select
            id="question-difficulty"
            className={selectClassName}
            {...register('difficulty')}
          >
            <option value="easy">简单</option>
            <option value="medium">中等</option>
            <option value="hard">困难</option>
          </select>
        </div>
      </div>

      <div className="flex flex-col gap-1.5">
        <Label htmlFor="question-stem">题干</Label>
        <Textarea id="question-stem" {...register('stem')} />
        {errors.stem ? (
          <p className="text-xs text-destructive">{errors.stem.message}</p>
        ) : null}
      </div>

      {isChoiceType(questionType) ? (
        <section className="flex flex-col gap-2">
          <div className="flex items-center justify-between gap-2">
            <h3 className="text-sm font-medium">选项</h3>
            <Button
              type="button"
              size="sm"
              variant="outline"
              onClick={() =>
                append({ key: nextOptionKey(options), text: '' })
              }
            >
              添加选项
            </Button>
          </div>
          <div className="flex flex-col gap-2">
            {fields.map((field, index) => (
              <div key={field.id} className="flex items-center gap-2">
                <Input
                  aria-label={`选项 ${index + 1} key`}
                  className="w-20 shrink-0"
                  {...register(`options.${index}.key`)}
                />
                <Input
                  aria-label={`选项 ${index + 1} 文本`}
                  {...register(`options.${index}.text`)}
                />
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  aria-label={`删除选项 ${index + 1}`}
                  onClick={() => removeOption(index)}
                >
                  删除
                </Button>
              </div>
            ))}
          </div>
          {firstFormErrorMessage(errors.options) ? (
            <p className="text-xs text-destructive">
              {firstFormErrorMessage(errors.options)}
            </p>
          ) : null}
        </section>
      ) : null}

      <div className="grid gap-3 md:grid-cols-2">
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="question-default-score">分值</Label>
          <Input
            id="question-default-score"
            type="number"
            step="0.01"
            {...register('default_score')}
          />
          {errors.default_score ? (
            <p className="text-xs text-destructive">
              {errors.default_score.message}
            </p>
          ) : null}
        </div>
      </div>
    </div>
  )
}
