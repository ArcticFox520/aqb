import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import type { ChangeType, QuestionVersion } from '@/lib/contracts/content'
import {
  DIFFICULTY_LABELS,
  QUESTION_TYPE_LABELS,
} from './question-form-schema'

const changeTypeLabels: Record<ChangeType, string> = {
  create: '创建',
  edit: '编辑',
  import: '导入',
  ai_generate: 'AI 生成',
  restore: '恢复版本',
}

function formatTime(value: number): string {
  if (!value) {
    return '—'
  }
  return new Date(value).toLocaleString('zh-CN', { hour12: false })
}

interface QuestionVersionHistoryProps {
  versions: QuestionVersion[]
  currentVersionNo: number
  canRestore: boolean
  onRestore: (version: QuestionVersion) => void
}

export function QuestionVersionHistory({
  versions,
  currentVersionNo,
  canRestore,
  onRestore,
}: QuestionVersionHistoryProps) {
  const sorted = [...versions].sort(
    (left, right) => right.version_no - left.version_no,
  )

  return (
    <section className="flex flex-col gap-3 rounded-xl border bg-card p-4">
      <h2 className="text-lg font-semibold">版本历史</h2>
      {sorted.length === 0 ? (
        <p className="text-sm text-muted-foreground">暂无版本记录。</p>
      ) : (
        <ol className="flex flex-col gap-3">
          {sorted.map((version) => (
            <li
              key={version.id}
              data-version-no={version.version_no}
              className="flex flex-col gap-2 rounded-lg border p-3"
            >
              <div className="flex flex-wrap items-center gap-2">
                <span className="font-medium">版本 {version.version_no}</span>
                {version.version_no === currentVersionNo ? (
                  <Badge>当前</Badge>
                ) : null}
                <Badge variant="outline">
                  {changeTypeLabels[version.change_type]}
                </Badge>
                <span className="text-xs text-muted-foreground">
                  {formatTime(version.created_at)}
                </span>
              </div>
              {version.change_note ? (
                <p className="text-sm text-muted-foreground">
                  {version.change_note}
                </p>
              ) : null}
              <div className="flex flex-col gap-1 text-sm">
                <p>
                  <span className="text-muted-foreground">题干：</span>
                  {version.snapshot.stem}
                </p>
                <p>
                  <span className="text-muted-foreground">题型：</span>
                  {QUESTION_TYPE_LABELS[version.snapshot.type]} ·{' '}
                  <span className="text-muted-foreground">难度：</span>
                  {DIFFICULTY_LABELS[version.snapshot.difficulty]}
                </p>
                {version.snapshot.reference_answer ? (
                  <p>
                    <span className="text-muted-foreground">参考答案：</span>
                    {version.snapshot.reference_answer}
                  </p>
                ) : null}
                {version.snapshot.tags.length > 0 ? (
                  <p>
                    <span className="text-muted-foreground">标签：</span>
                    {version.snapshot.tags
                      .map((tag) => tag.name)
                      .join('、')}
                  </p>
                ) : null}
                {version.snapshot.knowledge_points.length > 0 ? (
                  <p>
                    <span className="text-muted-foreground">知识点：</span>
                    {version.snapshot.knowledge_points
                      .map((point) => point.name)
                      .join('、')}
                  </p>
                ) : null}
              </div>
              {canRestore ? (
                <div>
                  <Button
                    size="sm"
                    variant="outline"
                    aria-label={`恢复版本 ${version.version_no}`}
                    onClick={() => onRestore(version)}
                  >
                    恢复
                  </Button>
                </div>
              ) : null}
            </li>
          ))}
        </ol>
      )}
    </section>
  )
}
