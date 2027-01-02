import { describe, expect, it } from 'vitest'
import type { components } from './generated/openapi'
import source from './generated/openapi.d.ts?raw'
import type {
  Category,
  ExportFile,
  ImportReport,
  KnowledgePoint,
  Question,
  QuestionBank,
  QuestionTag,
} from './contracts/content'
import type { PracticePreview, PracticeSessionDetail, GradingDetail } from './contracts/learning'
import type { ExamAttemptDetail, ExamDetail } from './contracts/exams'
import type {
  BackupView,
  CreateBackupRequest,
  RestorePrepareResult,
  RestoreStatus,
} from './contracts/backups'
import type { LearningSettingsView } from './contracts/settings'
import type { AiModel, AiProvider } from './contracts/ai'
import type { Document } from './contracts/documents'
import type { Job, JobEvent } from './contracts/jobs'
import type { ExportFileView } from './contracts/transfers'

type Schema = components['schemas']
type AssertAssignable<To, From extends To> = From extends To ? true : false

export type OpenApiDtoCompatibility = [
  AssertAssignable<Schema['QuestionBank'], QuestionBank>,
  AssertAssignable<Schema['Category'], Category>,
  AssertAssignable<Schema['KnowledgePoint'], KnowledgePoint>,
  AssertAssignable<Schema['QuestionTag'], QuestionTag>,
  AssertAssignable<Schema['Question'], Question>,
  AssertAssignable<Schema['ImportReport'], ImportReport>,
  AssertAssignable<Schema['ExportFile'], ExportFile>,
  AssertAssignable<Schema['PracticePreview'], PracticePreview>,
  AssertAssignable<Schema['PracticeSessionDetail'], PracticeSessionDetail>,
  AssertAssignable<Schema['GradingDetail'], GradingDetail>,
  AssertAssignable<Schema['ExamDetail'], ExamDetail>,
  AssertAssignable<Schema['ExamAttemptDetail'], ExamAttemptDetail>,
  AssertAssignable<Schema['BackupView'], BackupView>,
  AssertAssignable<Schema['CreateBackupRequest'], CreateBackupRequest>,
  AssertAssignable<Schema['RestorePrepareResult'], RestorePrepareResult>,
  AssertAssignable<Schema['RestoreStatus'], RestoreStatus>,
  AssertAssignable<Schema['LearningSettingsView'], LearningSettingsView>,
  AssertAssignable<Schema['AiProviderView'], AiProvider>,
  AssertAssignable<Schema['AiModelView'], AiModel>,
  AssertAssignable<Schema['DocumentView'], Document>,
  AssertAssignable<Schema['JobView'], Job>,
  AssertAssignable<Schema['JobEvent'], JobEvent>,
  AssertAssignable<Schema['ExportFileView'], ExportFileView>,
]


describe('generated OpenAPI TypeScript contract', () => {
  it('contains the current path contract and key DTOs', () => {
    for (const path of [
      '"/api/v1/question-banks"',
      '"/api/v1/practice/sessions/{id}"',
      '"/api/v1/grading/{id}"',
      '"/api/v1/exams/{id}"',
      '"/api/v1/settings"',
      '"/api/v1/backups"',
      '"/api/v1/questions/import-jobs"',
      '"/api/v1/exports"',
      '"/api/v1/security/lan/status"',
      '"/api/v1/jobs/{id}/events"',
      '"/api/v1/openapi.json"',
    ]) {
      expect(source).toContain(path)
    }
    for (const schema of [
      'QuestionBank: {',
      'PracticePreview: {',
      'GradingDetail: {',
      'ExamDetail: {',
      'SettingsView: {',
      'BackupView: {',
      'ExportFileView: {',
      'ExportFileFilter: {',
      'LanStatusView: {',
      'ImportReport: {',
      'ExportFile: {',
      'CreateBackupRequest: {',
      'JobEvent: {',
      'ErrorEnvelope: {',
    ]) {
      expect(source).toContain(schema)
    }
    expect(source).toContain('content_create_bank')
    expect(source).toContain('"application/json": components["schemas"]["CreateBank"]')
  })

  it('keeps generated core DTOs compatible with the Web client contracts', () => {
    expect(typeof source).toBe('string')
  })
})
