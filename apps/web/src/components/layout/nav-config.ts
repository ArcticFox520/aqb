import {
  BadgeCheck,
  BarChart3,
  Bot,
  CalendarClock,
  ClipboardList,
  DatabaseBackup,
  Files,
  FolderTree,
  LayoutDashboard,
  Library,
  Lightbulb,
  ListChecks,
  ListTodo,
  Notebook,
  Pencil,
  Settings,
  Sparkles,
  Star,
  type LucideIcon,
} from 'lucide-react'

export type NavStatus = 'ready' | 'planned'

export interface NavItem {
  id: string
  label: string
  description: string
  icon: LucideIcon
  status: NavStatus
  phase: string
  to?: string
  aliases?: string[]
}

export interface NavGroup {
  label: string
  items: NavItem[]
}

export const NAV_GROUPS: NavGroup[] = [
  {
    label: '总览',
    items: [
      {
        id: 'dashboard',
        label: '总览',
        description: '学习与系统状态',
        icon: LayoutDashboard,
        status: 'ready',
        phase: 'Phase 1',
        to: '/',
      },
    ],
  },
  {
    label: '内容',
    items: [
      {
        id: 'question-banks',
        label: '题库',
        description: '题库与归档',
        icon: Library,
        status: 'ready',
        phase: 'Phase 3',
        to: '/banks',
      },
      {
        id: 'questions',
        label: '题目',
        description: '题目、版本与审核',
        icon: ListChecks,
        status: 'ready',
        phase: 'Phase 3',
        to: '/questions',
      },
      {
        id: 'categories',
        label: '分类',
        description: '分类树管理',
        icon: FolderTree,
        status: 'ready',
        phase: 'Phase 3',
        to: '/categories',
      },
      {
        id: 'knowledge-points',
        label: '知识点',
        description: '知识点树与合并',
        icon: Lightbulb,
        status: 'ready',
        phase: 'Phase 3',
        to: '/knowledge-points',
      },
      {
        id: 'documents',
        label: '资料',
        description: '解析、OCR 与分块',
        icon: Files,
        status: 'ready',
        phase: 'Phase 4',
        to: '/documents',
      },
    ],
  },
  {
    label: 'AI',
    items: [
      {
        id: 'ai-generation',
        label: 'AI 生成',
        description: '出题与人工审核',
        icon: Sparkles,
        status: 'ready',
        phase: 'Phase 4',
        to: '/generations',
        aliases: ['/generate'],
      },
      {
        id: 'ai-providers',
        label: 'AI 服务商',
        description: '模型、能力与用途绑定',
        icon: Bot,
        status: 'ready',
        phase: 'Phase 4',
        to: '/ai/providers',
      },
    ],
  },
  {
    label: '学习',
    items: [
      {
        id: 'practice',
        label: '练习',
        description: '八种模式与草稿作答',
        icon: Pencil,
        status: 'ready',
        phase: 'Phase 5',
        to: '/practice',
      },
      {
        id: 'grading',
        label: '阅卷',
        description: '确认、改分与重判',
        icon: BadgeCheck,
        status: 'ready',
        phase: 'Phase 5',
        to: '/grading',
      },
      {
        id: 'mistakes',
        label: '错题',
        description: '错题与掌握状态',
        icon: Notebook,
        status: 'ready',
        phase: 'Phase 5',
        to: '/mistakes',
      },
      {
        id: 'favorites',
        label: '收藏',
        description: '收藏题目与备注',
        icon: Star,
        status: 'ready',
        phase: 'Phase 5',
        to: '/favorites',
      },
      {
        id: 'reviews',
        label: '复习',
        description: 'SM-2 与复习事件',
        icon: CalendarClock,
        status: 'ready',
        phase: 'Phase 5',
        to: '/reviews',
      },
      {
        id: 'exams',
        label: '考试',
        description: '组卷、快照与成绩',
        icon: ClipboardList,
        status: 'ready',
        phase: 'Phase 5',
        to: '/exams',
      },
      {
        id: 'statistics',
        label: '统计',
        description: '确认成绩与趋势',
        icon: BarChart3,
        status: 'ready',
        phase: 'Phase 5',
        to: '/statistics',
      },
    ],
  },
  {
    label: '系统',
    items: [
      {
        id: 'jobs',
        label: '任务',
        description: '持久化任务与日志',
        icon: ListTodo,
        status: 'ready',
        phase: 'Phase 2',
        to: '/jobs',
      },
      {
        id: 'settings',
        label: '设置',
        description: '系统健康与配置',
        icon: Settings,
        status: 'ready',
        phase: 'Phase 1',
        to: '/settings',
      },
      {
        id: 'backups',
        label: '备份',
        description: '备份、恢复与校验',
        icon: DatabaseBackup,
        status: 'ready',
        phase: 'Phase 6',
        to: '/backups',
      },
    ],
  },
]

export const READY_NAV_ITEMS = NAV_GROUPS.flatMap((group) =>
  group.items.filter((item) => item.status === 'ready'),
)

export function findNavLabel(pathname: string): string {
  const candidates = READY_NAV_ITEMS.flatMap((item) => {
    if (!item.to) {
      return []
    }
    const targets = [item.to, ...(item.aliases ?? [])]
    return targets
      .filter((target) =>
        target === '/'
          ? pathname === '/'
          : pathname === target || pathname.startsWith(`${target}/`),
      )
      .map((target) => ({ item, target }))
  }).sort((left, right) => right.target.length - left.target.length)
  return candidates[0]?.item.label ?? '页面'
}
