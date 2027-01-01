import { vi } from 'vitest'
import type { AqbClient, AppInfo, HealthReport } from '@/lib/api-contract'
import type {
  Category,
  ExportFile,
  ImportReport,
  KnowledgePoint,
  Question,
  QuestionBank,
  QuestionSource,
  QuestionTag,
  QuestionVersion,
  QuestionVersionSnapshot,
} from '@/lib/contracts/content'

const emptySource: QuestionSource = {
  document_id: null,
  page_numbers: [],
  snapshot: null,
  excerpt: null,
}

const baseBank: QuestionBank = {
  id: 'bank-1',
  name: 'Mock Bank',
  description: null,
  sort_order: 0,
  status: 'active',
  revision: 1,
  created_at: 0,
  updated_at: 0,
  deleted_at: null,
}

const baseCategory: Category = {
  id: 'category-1',
  bank_id: baseBank.id,
  parent_id: null,
  name: 'Mock Category',
  description: null,
  sort_order: 0,
  revision: 1,
  created_at: 0,
  updated_at: 0,
  deleted_at: null,
}

const baseKnowledgePoint: KnowledgePoint = {
  id: 'kp-1',
  bank_id: baseBank.id,
  parent_id: null,
  name: 'Mock Knowledge Point',
  description: null,
  origin: 'manual',
  source_ai_job_id: null,
  source_document_id: null,
  source_page_numbers: [],
  source_snapshot: null,
  source_excerpt: null,
  status: 'active',
  merged_into_id: null,
  sort_order: 0,
  revision: 1,
  created_at: 0,
  updated_at: 0,
  deleted_at: null,
}

const baseTag: QuestionTag = {
  id: 'tag-1',
  name: 'Mock Tag',
  revision: 1,
  created_at: 0,
  updated_at: 0,
  deleted_at: null,
}

const baseQuestion: Question = {
  id: 'question-1',
  bank_id: baseBank.id,
  category_id: null,
  type: 'true_false',
  stem: 'Mock Question',
  options: [],
  answer_json: true,
  reference_answer: null,
  explanation: null,
  difficulty: 'medium',
  default_score: 1,
  scoring_rubric: [],
  review_status: 'approved',
  status: 'active',
  created_via: 'manual',
  ai_generated: false,
  ai_generation_job_id: null,
  source: emptySource,
  knowledge_points: [],
  tags: [],
  current_version_no: 1,
  revision: 1,
  reviewed_at: null,
  rejected_reason: null,
  created_at: 0,
  updated_at: 0,
  deleted_at: null,
}

const baseSnapshot: QuestionVersionSnapshot = {
  snapshot_version: 1,
  bank_id: baseBank.id,
  category_id: null,
  type: 'true_false',
  stem: baseQuestion.stem,
  options: [],
  answer_json: true,
  reference_answer: null,
  explanation: null,
  difficulty: 'medium',
  default_score: 1,
  scoring_rubric: [],
  knowledge_points: [],
  tags: [],
  source: emptySource,
}

const baseVersion: QuestionVersion = {
  id: 'version-1',
  question_id: baseQuestion.id,
  version_no: 1,
  snapshot: baseSnapshot,
  snapshot_version: 1,
  change_type: 'create',
  change_note: null,
  created_at: 0,
}

const baseImportReport: ImportReport = {
  imported: 0,
  failed: 0,
  errors: [],
}

const baseExportFile: ExportFile = {
  filename: 'questions-export-mock.json',
  mime_type: 'application/json',
  content_base64: '',
}

export function mockQuestionBank(
  overrides: Partial<QuestionBank> = {},
): QuestionBank {
  return { ...baseBank, ...overrides }
}

export function mockCategory(
  overrides: Partial<Category> = {},
): Category {
  return { ...baseCategory, ...overrides }
}

export function mockKnowledgePoint(
  overrides: Partial<KnowledgePoint> = {},
): KnowledgePoint {
  return { ...baseKnowledgePoint, ...overrides }
}

export function mockTag(overrides: Partial<QuestionTag> = {}): QuestionTag {
  return { ...baseTag, ...overrides }
}

export function mockQuestion(overrides: Partial<Question> = {}): Question {
  return { ...baseQuestion, ...overrides }
}

export function mockQuestionVersion(
  overrides: Partial<QuestionVersion> = {},
): QuestionVersion {
  return { ...baseVersion, ...overrides }
}

export function mockImportReport(
  overrides: Partial<ImportReport> = {},
): ImportReport {
  return { ...baseImportReport, ...overrides }
}

export function mockExportFile(
  overrides: Partial<ExportFile> = {},
): ExportFile {
  return { ...baseExportFile, ...overrides }
}

export interface MockClientOverrides {
  getInfo?: AqbClient['getInfo']
  getHealth?: AqbClient['getHealth']
  questionBanks?: Partial<AqbClient['questionBanks']>
  categories?: Partial<AqbClient['categories']>
  knowledgePoints?: Partial<AqbClient['knowledgePoints']>
  tags?: Partial<AqbClient['tags']>
  questions?: Partial<AqbClient['questions']>
}

export function makeMockClient(
  overrides: MockClientOverrides = {},
): AqbClient {
  const client: AqbClient = {
    getInfo: vi.fn(
      async (): Promise<AppInfo> => ({
        name: 'AQB Next',
        version: '0.1.0',
      }),
    ),
    getHealth: vi.fn(
      async (): Promise<HealthReport> => ({
        status: 'ok',
        version: '0.1.0',
      }),
    ),
    questionBanks: {
      list: vi.fn(async () => ({ items: [], total: 0 })),
      get: vi.fn(async () => mockQuestionBank()),
      create: vi.fn(async () => mockQuestionBank()),
      update: vi.fn(async () => mockQuestionBank()),
      delete: vi.fn(async () => {}),
    },
    categories: {
      list: vi.fn(async () => ({ items: [], total: 0 })),
      get: vi.fn(async () => mockCategory()),
      create: vi.fn(async () => mockCategory()),
      update: vi.fn(async () => mockCategory()),
      delete: vi.fn(async () => {}),
    },
    knowledgePoints: {
      list: vi.fn(async () => ({ items: [], total: 0 })),
      get: vi.fn(async () => mockKnowledgePoint()),
      create: vi.fn(async () => mockKnowledgePoint()),
      update: vi.fn(async () => mockKnowledgePoint()),
      delete: vi.fn(async () => {}),
      merge: vi.fn(async () => mockKnowledgePoint()),
    },
    tags: {
      list: vi.fn(async () => ({ items: [], total: 0 })),
      get: vi.fn(async () => mockTag()),
      create: vi.fn(async () => mockTag()),
      update: vi.fn(async () => mockTag()),
      delete: vi.fn(async () => {}),
    },
    questions: {
      list: vi.fn(async () => ({
        items: [],
        total: 0,
        page: 1,
        page_size: 20,
      })),
      get: vi.fn(async () => mockQuestion()),
      create: vi.fn(async () => mockQuestion()),
      update: vi.fn(async () => mockQuestion()),
      delete: vi.fn(async () => {}),
      restore: vi.fn(async () => mockQuestion()),
      versions: vi.fn(async () => ({ items: [], total: 0 })),
      version: vi.fn(async () => mockQuestionVersion()),
      restoreVersion: vi.fn(async () => mockQuestion()),
      import: vi.fn(async () => mockImportReport()),
      export: vi.fn(async () => mockExportFile()),
    },
  }

  return {
    ...client,
    getInfo: overrides.getInfo ?? client.getInfo,
    getHealth: overrides.getHealth ?? client.getHealth,
    questionBanks: {
      ...client.questionBanks,
      ...overrides.questionBanks,
    },
    categories: {
      ...client.categories,
      ...overrides.categories,
    },
    knowledgePoints: {
      ...client.knowledgePoints,
      ...overrides.knowledgePoints,
    },
    tags: {
      ...client.tags,
      ...overrides.tags,
    },
    questions: {
      ...client.questions,
      ...overrides.questions,
    },
  }
}
