import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card'
import { Checkbox } from '@/components/ui/checkbox'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { Skeleton } from '@/components/ui/skeleton'
import { useAqbClient } from '@/lib/client-context'
import { learningKeys } from '@/features/learning/query-keys'
import { errorMessage } from '@/features/learning/shared'
import type { LearningSettingsView } from '@/lib/contracts/settings'

function SettingsForm({ view }: { view: LearningSettingsView }) {
  const client = useAqbClient()
  const queryClient = useQueryClient()
  const [includeExams, setIncludeExams] = useState(view.settings.review_include_exams)
  const [autoSubmit, setAutoSubmit] = useState(view.settings.exam_auto_submit_on_timeout)
  const [timezone, setTimezone] = useState(view.settings.stats_timezone)
  const [ratio, setRatio] = useState(String(view.settings.stats_subjective_correct_ratio))
  const [error, setError] = useState<string | null>(null)
  const [saved, setSaved] = useState(false)
  const mutation = useMutation({
    mutationFn: () =>
      client.settings.update({
        review_include_exams: includeExams,
        exam_auto_submit_on_timeout: autoSubmit,
        stats_timezone: timezone.trim(),
        stats_subjective_correct_ratio: Number(ratio),
      }),
    onSuccess: () => {
      setError(null)
      setSaved(true)
      void queryClient.invalidateQueries({ queryKey: learningKeys.settings.all })
      void queryClient.invalidateQueries({ queryKey: learningKeys.statistics.all })
    },
    onError: (value) => {
      setSaved(false)
      setError(errorMessage(value))
    },
  })
  return (
    <div className="space-y-3">
      <label className="flex items-center gap-2 text-sm">
        <Checkbox
          checked={includeExams}
          onCheckedChange={(value) => setIncludeExams(value === true)}
        />
        考试正式评分纳入复习调度
      </label>
      <label className="flex items-center gap-2 text-sm">
        <Checkbox
          checked={autoSubmit}
          onCheckedChange={(value) => setAutoSubmit(value === true)}
        />
        考试超时自动交卷
      </label>
      <div className="grid gap-2 sm:grid-cols-2">
        <div className="space-y-1">
          <Label htmlFor="learning-timezone">统计时区</Label>
          <Input
            id="learning-timezone"
            value={timezone}
            onChange={(event) => setTimezone(event.target.value)}
            placeholder="Asia/Shanghai"
          />
        </div>
        <div className="space-y-1">
          <Label htmlFor="learning-ratio">主观题正确率阈值（0–1）</Label>
          <Input
            id="learning-ratio"
            type="number"
            step="0.05"
            min={0}
            max={1}
            value={ratio}
            onChange={(event) => setRatio(event.target.value)}
          />
        </div>
      </div>
      {error && (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      )}
      {saved && <p className="text-sm text-muted-foreground">已保存并重建统计缓存。</p>}
      <Button disabled={mutation.isPending} onClick={() => mutation.mutate()}>
        保存学习设置
      </Button>
      <p className="text-xs text-muted-foreground">
        SM-2 参数固定：初始 {view.sm2_policy.initial_interval_days} 天，ease{' '}
        {view.sm2_policy.ease_default}，最低 {view.sm2_policy.min_ease}，掌握阈值{' '}
        {view.sm2_policy.mastered_interval_days} 天；缓存版本{' '}
        {view.stats_state.caliber_version}，时区 {view.stats_state.timezone}。
      </p>
    </div>
  )
}

export function LearningSettingsCard() {
  const client = useAqbClient()
  const query = useQuery({
    queryKey: learningKeys.settings.detail,
    queryFn: () => client.settings.get(),
  })
  return (
    <Card>
      <CardHeader>
        <CardTitle>学习设置</CardTitle>
        <CardDescription>四项可编辑设置；修改时区或阈值会立即重建统计缓存。</CardDescription>
      </CardHeader>
      <CardContent>
        {query.isPending ? (
          <Skeleton className="h-32 w-full" />
        ) : query.isError ? (
          <p role="alert" className="text-sm text-destructive">
            无法加载学习设置：{errorMessage(query.error)}
          </p>
        ) : (
          <SettingsForm key={`${query.data.stats_state.rebuilt_at}-${query.data.settings.stats_timezone}`} view={query.data} />
        )}
      </CardContent>
    </Card>
  )
}
