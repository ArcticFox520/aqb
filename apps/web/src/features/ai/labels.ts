import type {
  AiCapabilityKind,
  AiCapabilitySource,
  AiProbeCheck,
  AiProbeStatus,
  AiPurpose,
  AiTestStatus,
  AiUsageStatus,
  GenerationStatus,
  GenerationTaskType,
} from '@/lib/contracts/ai'
import type { ReviewStatus } from '@/lib/contracts/content'

export const AI_PURPOSE_LABELS: Record<AiPurpose, string> = {
  knowledge_extraction: '知识点提取',
  question_generation: '题目生成',
}

export const AI_TEST_STATUS_LABELS: Record<AiTestStatus, string> = {
  ok: '正常',
  failed: '失败',
}

export const AI_PROBE_STATUS_LABELS: Record<AiProbeStatus, string> = {
  ok: '正常',
  partial: '部分可用',
  failed: '失败',
}

export const AI_USAGE_STATUS_LABELS: Record<AiUsageStatus, string> = {
  success: '成功',
  error: '错误',
  timeout: '超时',
  cancelled: '已取消',
}

export const AI_CAPABILITY_KIND_LABELS: Record<AiCapabilityKind, string> = {
  structured_output: '结构化输出',
  json_mode: 'JSON 模式',
  vision: '视觉',
}

export const AI_CAPABILITY_SOURCE_LABELS: Record<
  AiCapabilitySource,
  string
> = {
  probe: '探测',
  manual: '手动',
  default: '默认',
}

export const AI_PROBE_CHECK_LABELS: Record<AiProbeCheck, string> = {
  connectivity: '连通性',
  structured_output: '结构化输出',
  vision: '视觉',
}

export const GENERATION_TASK_TYPE_LABELS: Record<
  GenerationTaskType,
  string
> = {
  knowledge_extraction: '知识点提取',
  question_generation: '题目生成',
}

export const GENERATION_STATUS_LABELS: Record<GenerationStatus, string> = {
  pending: '等待中',
  running: '运行中',
  succeeded: '已完成',
  partial: '部分完成',
  failed: '失败',
  cancelled: '已取消',
}

export const QUESTION_REVIEW_STATUS_LABELS: Record<ReviewStatus, string> = {
  pending_review: '待审核',
  approved: '已通过',
  rejected: '已驳回',
}
