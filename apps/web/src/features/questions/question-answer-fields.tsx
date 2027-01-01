import { useWatch, type UseFormReturn } from 'react-hook-form'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Textarea } from '@/components/ui/textarea'
import { isSubjectiveType, type QuestionFormValues } from './question-form-schema'

const selectClassName =
  'h-8 w-full rounded-lg border border-input bg-transparent px-2.5 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30'

export function QuestionAnswerFields({
  form,
}: {
  form: UseFormReturn<QuestionFormValues>
}) {
  const {
    register,
    setValue,
    formState: { errors },
  } = form
  const questionType = useWatch({ control: form.control, name: 'question_type' })
  const options = useWatch({ control: form.control, name: 'options' }) ?? []
  const singleAnswer =
    useWatch({ control: form.control, name: 'single_answer' }) ?? ''
  const multipleAnswers =
    useWatch({ control: form.control, name: 'multiple_answers' }) ?? []
  const trueFalseAnswer =
    useWatch({ control: form.control, name: 'true_false_answer' }) ?? 'true'
  const fillBlankAnswers =
    useWatch({ control: form.control, name: 'fill_blank_answers' }) ?? ['']

  const optionKeys = options
    .map((option) => option.key.trim())
    .filter((key) => key !== '')

  function toggleMultiple(key: string, checked: boolean) {
    const next = checked
      ? Array.from(new Set([...multipleAnswers, key]))
      : multipleAnswers.filter((answer) => answer !== key)
    setValue('multiple_answers', next, { shouldDirty: true })
  }

  return (
    <div className="flex flex-col gap-3">
      {questionType === 'single_choice' ? (
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="question-single-answer">正确答案</Label>
          <select
            id="question-single-answer"
            className={selectClassName}
            value={singleAnswer}
            onChange={(event) =>
              setValue('single_answer', event.target.value, {
                shouldDirty: true,
              })
            }
          >
            <option value="">请选择正确答案</option>
            {optionKeys.map((key) => (
              <option key={key} value={key}>
                {key}
              </option>
            ))}
          </select>
          {errors.single_answer ? (
            <p className="text-xs text-destructive">
              {errors.single_answer.message}
            </p>
          ) : null}
        </div>
      ) : null}

      {questionType === 'multiple_choice' ? (
        <fieldset className="flex flex-col gap-1.5">
          <legend className="text-sm font-medium">正确答案</legend>
          <div className="flex flex-wrap gap-3">
            {optionKeys.length === 0 ? (
              <span className="text-sm text-muted-foreground">
                请先填写选项
              </span>
            ) : (
              optionKeys.map((key) => (
                <label
                  key={key}
                  className="flex items-center gap-1.5 text-sm"
                >
                  <input
                    type="checkbox"
                    className="size-4"
                    aria-label={`选择答案 ${key}`}
                    checked={multipleAnswers.includes(key)}
                    onChange={(event) =>
                      toggleMultiple(key, event.target.checked)
                    }
                  />
                  <span>{key}</span>
                </label>
              ))
            )}
          </div>
          {errors.multiple_answers ? (
            <p className="text-xs text-destructive">
              {errors.multiple_answers.message}
            </p>
          ) : null}
        </fieldset>
      ) : null}

      {questionType === 'true_false' ? (
        <div className="flex flex-col gap-1.5">
          <Label htmlFor="question-true-false-answer">正确答案</Label>
          <select
            id="question-true-false-answer"
            className={selectClassName}
            value={trueFalseAnswer}
            onChange={(event) =>
              setValue(
                'true_false_answer',
                event.target.value as 'true' | 'false',
                {
                shouldDirty: true,
                },
              )
            }
          >
            <option value="true">正确</option>
            <option value="false">错误</option>
          </select>
        </div>
      ) : null}

      {questionType === 'fill_blank' ? (
        <section className="flex flex-col gap-2">
          <div className="flex items-center justify-between gap-2">
            <h3 className="text-sm font-medium">填空答案</h3>
            <Button
              type="button"
              size="sm"
              variant="outline"
              onClick={() =>
                setValue('fill_blank_answers', [...fillBlankAnswers, ''], {
                  shouldDirty: true,
                })
              }
            >
              添加填空
            </Button>
          </div>
          {fillBlankAnswers.map((answer, index) => (
            <div key={index} className="flex items-center gap-2">
              <Input
                aria-label={`填空 ${index + 1}`}
                value={answer}
                onChange={(event) => {
                  const next = fillBlankAnswers.map((value, position) =>
                    position === index ? event.target.value : value,
                  )
                  setValue('fill_blank_answers', next, { shouldDirty: true })
                }}
              />
              <Button
                type="button"
                size="sm"
                variant="outline"
                aria-label={`删除填空 ${index + 1}`}
                onClick={() =>
                  setValue(
                    'fill_blank_answers',
                    fillBlankAnswers.filter((_, position) => position !== index),
                    { shouldDirty: true },
                  )
                }
              >
                删除
              </Button>
            </div>
          ))}
          {errors.fill_blank_answers ? (
            <p className="text-xs text-destructive">
              {errors.fill_blank_answers.message}
            </p>
          ) : null}
        </section>
      ) : null}

      {isSubjectiveType(questionType) ? (
        <p className="text-sm text-muted-foreground">
          主观题请填写下方参考答案。
        </p>
      ) : null}

      <div className="flex flex-col gap-1.5">
        <Label htmlFor="question-reference-answer">参考答案</Label>
        <Textarea
          id="question-reference-answer"
          {...register('reference_answer')}
        />
        {errors.reference_answer ? (
          <p className="text-xs text-destructive">
            {errors.reference_answer.message}
          </p>
        ) : null}
      </div>

      <div className="flex flex-col gap-1.5">
        <Label htmlFor="question-explanation">解析</Label>
        <Textarea id="question-explanation" {...register('explanation')} />
      </div>
    </div>
  )
}
