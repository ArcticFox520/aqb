import type {
  AiCapabilityKind,
  AiCapabilitySource,
  AiProbeCheck,
  AiProbeStatus,
  AiPurpose,
  AiTestStatus,
  AiUsageStatus,
} from '@/lib/contracts/ai'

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
