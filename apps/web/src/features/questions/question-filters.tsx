import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import type {
  Category,
  Difficulty,
  QuestionBank,
  QuestionFilter,
  QuestionType,
  QuestionTag,
  ReviewFilter,
  QuestionStatusFilter,
} from '@/lib/contracts/content'

const selectClassName =
  'h-8 w-full rounded-lg border border-input bg-transparent px-2.5 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 disabled:cursor-not-allowed disabled:opacity-50 dark:bg-input/30'

const questionTypeOptions: Array<[QuestionType, string]> = [
  ['single_choice', '单选题'],
  ['multiple_choice', '多选题'],
  ['true_false', '判断题'],
  ['fill_blank', '填空题'],
  ['short_answer', '简答题'],
  ['calculation', '计算题'],
  ['comprehensive', '综合题'],
]

const difficultyOptions: Array<[Difficulty, string]> = [
  ['easy', '简单'],
  ['medium', '中等'],
  ['hard', '困难'],
]

const reviewOptions: Array<[ReviewFilter, string]> = [
  ['approved', '已通过'],
  ['pending_review', '待审核'],
  ['rejected', '已驳回'],
  ['all', '全部'],
]

const statusOptions: Array<[QuestionStatusFilter, string]> = [
  ['active', '启用'],
  ['archived', '已归档'],
  ['all', '全部'],
]

interface QuestionFiltersProps {
  filter: QuestionFilter
  banks: QuestionBank[]
  categories: Category[]
  tags: QuestionTag[]
  onChange: (patch: Partial<QuestionFilter>) => void
}

export function QuestionFilters({
  filter,
  banks,
  categories,
  tags,
  onChange,
}: QuestionFiltersProps) {
  return (
    <section
      aria-label="题目筛选"
      className="grid gap-3 rounded-xl border bg-card p-4 md:grid-cols-2 xl:grid-cols-4"
    >
      <div className="flex flex-col gap-1.5">
        <Label htmlFor="question-filter-q">搜索</Label>
        <Input
          id="question-filter-q"
          placeholder="题干、解析、参考答案"
          value={filter.q ?? ''}
          onChange={(event) =>
            onChange({
              q: event.target.value === '' ? undefined : event.target.value,
            })
          }
        />
      </div>

      <div className="flex flex-col gap-1.5">
        <Label htmlFor="question-filter-bank">题库</Label>
        <select
          id="question-filter-bank"
          className={selectClassName}
          value={filter.bank_id ?? ''}
          onChange={(event) =>
            onChange({
              bank_id:
                event.target.value === '' ? undefined : event.target.value,
              category_id: undefined,
            })
          }
        >
          <option value="">全部题库</option>
          {banks.map((bank) => (
            <option key={bank.id} value={bank.id}>
              {bank.name}
            </option>
          ))}
        </select>
      </div>

      <div className="flex flex-col gap-1.5">
        <Label htmlFor="question-filter-category">分类</Label>
        <select
          id="question-filter-category"
          className={selectClassName}
          disabled={!filter.bank_id}
          value={filter.category_id ?? ''}
          onChange={(event) =>
            onChange({
              category_id:
                event.target.value === '' ? undefined : event.target.value,
            })
          }
        >
          <option value="">全部分类</option>
          {categories.map((category) => (
            <option key={category.id} value={category.id}>
              {category.name}
            </option>
          ))}
        </select>
      </div>

      <div className="flex flex-col gap-1.5">
        <Label htmlFor="question-filter-tag">标签</Label>
        <select
          id="question-filter-tag"
          className={selectClassName}
          value={filter.tag_id ?? ''}
          onChange={(event) =>
            onChange({
              tag_id:
                event.target.value === '' ? undefined : event.target.value,
            })
          }
        >
          <option value="">全部标签</option>
          {tags.map((tag) => (
            <option key={tag.id} value={tag.id}>
              {tag.name}
            </option>
          ))}
        </select>
      </div>

      <div className="flex flex-col gap-1.5">
        <Label htmlFor="question-filter-type">题型</Label>
        <select
          id="question-filter-type"
          className={selectClassName}
          value={filter.type ?? ''}
          onChange={(event) =>
            onChange({
              type:
                event.target.value === ''
                  ? undefined
                  : (event.target.value as QuestionType),
            })
          }
        >
          <option value="">全部题型</option>
          {questionTypeOptions.map(([value, label]) => (
            <option key={value} value={value}>
              {label}
            </option>
          ))}
        </select>
      </div>

      <div className="flex flex-col gap-1.5">
        <Label htmlFor="question-filter-difficulty">难度</Label>
        <select
          id="question-filter-difficulty"
          className={selectClassName}
          value={filter.difficulty ?? ''}
          onChange={(event) =>
            onChange({
              difficulty:
                event.target.value === ''
                  ? undefined
                  : (event.target.value as Difficulty),
            })
          }
        >
          <option value="">全部难度</option>
          {difficultyOptions.map(([value, label]) => (
            <option key={value} value={value}>
              {label}
            </option>
          ))}
        </select>
      </div>

      <div className="flex flex-col gap-1.5">
        <Label htmlFor="question-filter-review">审核状态</Label>
        <select
          id="question-filter-review"
          className={selectClassName}
          value={filter.review_status ?? 'approved'}
          onChange={(event) =>
            onChange({
              review_status: event.target.value as ReviewFilter,
            })
          }
        >
          {reviewOptions.map(([value, label]) => (
            <option key={value} value={value}>
              {label}
            </option>
          ))}
        </select>
      </div>

      <div className="flex flex-col gap-1.5">
        <Label htmlFor="question-filter-status">题目状态</Label>
        <select
          id="question-filter-status"
          className={selectClassName}
          value={filter.status ?? 'active'}
          onChange={(event) =>
            onChange({
              status: event.target.value as QuestionStatusFilter,
            })
          }
        >
          {statusOptions.map(([value, label]) => (
            <option key={value} value={value}>
              {label}
            </option>
          ))}
        </select>
      </div>

      <div className="flex flex-col gap-1.5">
        <Label htmlFor="question-filter-sort">排序字段</Label>
        <select
          id="question-filter-sort"
          className={selectClassName}
          value={filter.sort ?? 'created_at'}
          onChange={(event) =>
            onChange({
              sort: event.target.value as QuestionFilter['sort'],
            })
          }
        >
          <option value="created_at">创建时间</option>
          <option value="updated_at">更新时间</option>
          <option value="difficulty">难度</option>
          <option value="default_score">分值</option>
        </select>
      </div>

      <div className="flex flex-col gap-1.5">
        <Label htmlFor="question-filter-order">排序方向</Label>
        <select
          id="question-filter-order"
          className={selectClassName}
          value={filter.order ?? 'desc'}
          onChange={(event) =>
            onChange({
              order: event.target.value as QuestionFilter['order'],
            })
          }
        >
          <option value="desc">降序</option>
          <option value="asc">升序</option>
        </select>
      </div>

      <div className="flex items-center gap-2 self-end">
        <input
          id="question-filter-subcategories"
          type="checkbox"
          className="size-4"
          checked={filter.include_subcategories ?? true}
          onChange={(event) =>
            onChange({ include_subcategories: event.target.checked })
          }
        />
        <Label htmlFor="question-filter-subcategories">包含子分类</Label>
      </div>

      <div className="flex items-center gap-2 self-end">
        <input
          id="question-filter-deleted"
          type="checkbox"
          className="size-4"
          checked={filter.include_deleted ?? false}
          onChange={(event) =>
            onChange({ include_deleted: event.target.checked })
          }
        />
        <Label htmlFor="question-filter-deleted">包含已删除</Label>
      </div>
    </section>
  )
}
