//! Thin Tauri command adapter for Phase 5 learning operations.

use aqb_application::content::Page;
use aqb_application::learning::*;
use aqb_application::Application;
use aqb_common::{AppError, CommandError};
use tauri::State;

use crate::commands::DesktopState;
use crate::commands_content::DeletedPayload;

type PracticePage<T> = Page<T>;

fn learning(application: &Application) -> Result<&LearningService, CommandError> {
    application.learning().map_err(CommandError::from)
}

fn learning_error(error: LearningError) -> CommandError {
    CommandError::from(AppError::from(error))
}
pub async fn practice_preview_for(
    application: &Application,
    request: PracticeSelectionRequest,
) -> Result<PracticePreview, CommandError> {
    learning(application)?
        .preview_practice(request)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn practice_preview(
    state: State<'_, DesktopState>,
    request: PracticeSelectionRequest,
) -> Result<PracticePreview, CommandError> {
    practice_preview_for(state.application(), request).await
}
pub async fn practice_create_for(
    application: &Application,
    request: CreatePracticeRequest,
    idempotency_key: Option<String>,
) -> Result<CreatePracticeResult, CommandError> {
    learning(application)?
        .create_practice(request, idempotency_key.as_deref())
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn practice_create(
    state: State<'_, DesktopState>,
    request: CreatePracticeRequest,
    idempotency_key: Option<String>,
) -> Result<CreatePracticeResult, CommandError> {
    practice_create_for(state.application(), request, idempotency_key).await
}
pub async fn practice_list_sessions_for(
    application: &Application,
    request: PracticeSessionFilter,
) -> Result<PracticePage<PracticeSessionSummary>, CommandError> {
    learning(application)?
        .list_practice_sessions(request)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn practice_list_sessions(
    state: State<'_, DesktopState>,
    request: PracticeSessionFilter,
) -> Result<PracticePage<PracticeSessionSummary>, CommandError> {
    practice_list_sessions_for(state.application(), request).await
}
pub async fn practice_get_session_for(
    application: &Application,
    id: &str,
) -> Result<PracticeSessionDetail, CommandError> {
    learning(application)?
        .get_practice_session(id)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn practice_get_session(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<PracticeSessionDetail, CommandError> {
    practice_get_session_for(state.application(), &id).await
}
pub async fn practice_save_answer_for(
    application: &Application,
    id: &str,
    request: SaveAnswerRequest,
) -> Result<PracticeSessionDetail, CommandError> {
    learning(application)?
        .save_answer(id, request)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn practice_save_answer(
    state: State<'_, DesktopState>,
    id: String,
    request: SaveAnswerRequest,
) -> Result<PracticeSessionDetail, CommandError> {
    practice_save_answer_for(state.application(), &id, request).await
}
pub async fn practice_submit_for(
    application: &Application,
    id: &str,
    request: SubmitPracticeRequest,
    idempotency_key: Option<String>,
) -> Result<SubmitPracticeResult, CommandError> {
    learning(application)?
        .submit_practice(id, request, idempotency_key.as_deref())
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn practice_submit(
    state: State<'_, DesktopState>,
    id: String,
    request: SubmitPracticeRequest,
    idempotency_key: Option<String>,
) -> Result<SubmitPracticeResult, CommandError> {
    practice_submit_for(state.application(), &id, request, idempotency_key).await
}
pub async fn practice_pause_for(
    application: &Application,
    id: &str,
) -> Result<PracticeSessionDetail, CommandError> {
    learning(application)?
        .pause_session(id)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn practice_pause(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<PracticeSessionDetail, CommandError> {
    practice_pause_for(state.application(), &id).await
}
pub async fn practice_resume_for(
    application: &Application,
    id: &str,
) -> Result<PracticeSessionDetail, CommandError> {
    learning(application)?
        .resume_session(id)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn practice_resume(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<PracticeSessionDetail, CommandError> {
    practice_resume_for(state.application(), &id).await
}
pub async fn practice_finish_for(
    application: &Application,
    id: &str,
    request: FinishPracticeRequest,
) -> Result<PracticeSessionDetail, CommandError> {
    learning(application)?
        .finish_session(id, request)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn practice_finish(
    state: State<'_, DesktopState>,
    id: String,
    request: FinishPracticeRequest,
) -> Result<PracticeSessionDetail, CommandError> {
    practice_finish_for(state.application(), &id, request).await
}
pub async fn practice_upload_attachments_for(
    application: &Application,
    id: &str,
    request: UploadAttachmentsRequest,
) -> Result<AnswerAttachmentsResult, CommandError> {
    learning(application)?
        .upload_attachments(id, request)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn practice_upload_attachments(
    state: State<'_, DesktopState>,
    id: String,
    request: UploadAttachmentsRequest,
) -> Result<AnswerAttachmentsResult, CommandError> {
    practice_upload_attachments_for(state.application(), &id, request).await
}
pub async fn practice_reorder_attachments_for(
    application: &Application,
    id: &str,
    request: ReorderAttachmentsRequest,
) -> Result<AnswerAttachmentsResult, CommandError> {
    learning(application)?
        .reorder_attachments(id, request)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn practice_reorder_attachments(
    state: State<'_, DesktopState>,
    id: String,
    request: ReorderAttachmentsRequest,
) -> Result<AnswerAttachmentsResult, CommandError> {
    practice_reorder_attachments_for(state.application(), &id, request).await
}
pub async fn practice_process_attachment_for(
    application: &Application,
    id: &str,
    request: ProcessAttachmentRequest,
    attachment_id: &str,
) -> Result<AnswerAttachmentsResult, CommandError> {
    learning(application)?
        .process_attachment(id, attachment_id, request)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn practice_process_attachment(
    state: State<'_, DesktopState>,
    id: String,
    request: ProcessAttachmentRequest,
    attachment_id: String,
) -> Result<AnswerAttachmentsResult, CommandError> {
    practice_process_attachment_for(state.application(), &id, request, &attachment_id).await
}
pub async fn practice_delete_attachment_for(
    application: &Application,
    id: &str,
    attachment_id: &str,
) -> Result<AnswerAttachmentsResult, CommandError> {
    learning(application)?
        .delete_attachment(id, attachment_id)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn practice_delete_attachment(
    state: State<'_, DesktopState>,
    id: String,
    attachment_id: String,
) -> Result<AnswerAttachmentsResult, CommandError> {
    practice_delete_attachment_for(state.application(), &id, &attachment_id).await
}
pub async fn learning_attachment_content_for(
    application: &Application,
    attachment_id: &str,
    variant: Option<&str>,
) -> Result<AttachmentContent, CommandError> {
    learning(application)?
        .get_attachment_content(attachment_id, variant)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn learning_attachment_content(
    state: State<'_, DesktopState>,
    attachment_id: String,
    variant: Option<String>,
) -> Result<AttachmentContent, CommandError> {
    learning_attachment_content_for(state.application(), &attachment_id, variant.as_deref()).await
}
pub async fn practice_trigger_recognition_for(
    application: &Application,
    id: &str,
    request: TriggerRecognitionRequest,
) -> Result<TriggerRecognitionResult, CommandError> {
    learning(application)?
        .trigger_recognition(id, request)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn practice_trigger_recognition(
    state: State<'_, DesktopState>,
    id: String,
    request: TriggerRecognitionRequest,
) -> Result<TriggerRecognitionResult, CommandError> {
    practice_trigger_recognition_for(state.application(), &id, request).await
}
pub async fn practice_confirm_recognition_for(
    application: &Application,
    id: &str,
    request: ConfirmRecognitionRequest,
) -> Result<RecognitionConfirmResult, CommandError> {
    learning(application)?
        .confirm_recognition(id, request)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn practice_confirm_recognition(
    state: State<'_, DesktopState>,
    id: String,
    request: ConfirmRecognitionRequest,
) -> Result<RecognitionConfirmResult, CommandError> {
    practice_confirm_recognition_for(state.application(), &id, request).await
}
pub async fn practice_recognition_capabilities_for(
    application: &Application,
) -> Result<RecognitionCapabilities, CommandError> {
    Ok(learning(application)?.recognition_capabilities().await)
}
#[tauri::command]
pub async fn practice_recognition_capabilities(
    state: State<'_, DesktopState>,
) -> Result<RecognitionCapabilities, CommandError> {
    practice_recognition_capabilities_for(state.application()).await
}
pub async fn grading_list_for(
    application: &Application,
    request: GradingFilter,
) -> Result<PracticePage<GradingListItem>, CommandError> {
    learning(application)?
        .list_gradings(request)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn grading_list(
    state: State<'_, DesktopState>,
    request: GradingFilter,
) -> Result<PracticePage<GradingListItem>, CommandError> {
    grading_list_for(state.application(), request).await
}
pub async fn grading_get_for(
    application: &Application,
    id: &str,
) -> Result<GradingDetail, CommandError> {
    learning(application)?
        .get_grading(id)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn grading_get(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<GradingDetail, CommandError> {
    grading_get_for(state.application(), &id).await
}
pub async fn grading_confirm_for(
    application: &Application,
    id: &str,
    idempotency_key: Option<String>,
) -> Result<GradingActionResult, CommandError> {
    learning(application)?
        .confirm_grading(id, idempotency_key.as_deref())
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn grading_confirm(
    state: State<'_, DesktopState>,
    id: String,
    idempotency_key: Option<String>,
) -> Result<GradingActionResult, CommandError> {
    grading_confirm_for(state.application(), &id, idempotency_key).await
}
pub async fn grading_adjust_for(
    application: &Application,
    id: &str,
    request: AdjustGradingRequest,
    idempotency_key: Option<String>,
) -> Result<GradingActionResult, CommandError> {
    learning(application)?
        .adjust_grading(id, request, idempotency_key.as_deref())
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn grading_adjust(
    state: State<'_, DesktopState>,
    id: String,
    request: AdjustGradingRequest,
    idempotency_key: Option<String>,
) -> Result<GradingActionResult, CommandError> {
    grading_adjust_for(state.application(), &id, request, idempotency_key).await
}
pub async fn grading_reject_for(
    application: &Application,
    id: &str,
    request: RejectGradingRequest,
    idempotency_key: Option<String>,
) -> Result<GradingActionResult, CommandError> {
    learning(application)?
        .reject_grading(id, request, idempotency_key.as_deref())
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn grading_reject(
    state: State<'_, DesktopState>,
    id: String,
    request: RejectGradingRequest,
    idempotency_key: Option<String>,
) -> Result<GradingActionResult, CommandError> {
    grading_reject_for(state.application(), &id, request, idempotency_key).await
}
pub async fn grading_regrade_for(
    application: &Application,
    id: &str,
    idempotency_key: Option<String>,
) -> Result<RegradeGradingResult, CommandError> {
    learning(application)?
        .regrade_grading(id, idempotency_key.as_deref())
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn grading_regrade(
    state: State<'_, DesktopState>,
    id: String,
    idempotency_key: Option<String>,
) -> Result<RegradeGradingResult, CommandError> {
    grading_regrade_for(state.application(), &id, idempotency_key).await
}
pub async fn grading_batch_confirm_for(
    application: &Application,
    request: BatchConfirmRequest,
) -> Result<BatchConfirmResult, CommandError> {
    learning(application)?
        .batch_confirm_gradings(request)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn grading_batch_confirm(
    state: State<'_, DesktopState>,
    request: BatchConfirmRequest,
) -> Result<BatchConfirmResult, CommandError> {
    grading_batch_confirm_for(state.application(), request).await
}
pub async fn mistakes_list_for(
    application: &Application,
    request: MistakeFilter,
) -> Result<PracticePage<MistakeItem>, CommandError> {
    learning(application)?
        .list_mistakes(request)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn mistakes_list(
    state: State<'_, DesktopState>,
    request: MistakeFilter,
) -> Result<PracticePage<MistakeItem>, CommandError> {
    mistakes_list_for(state.application(), request).await
}
pub async fn mistake_update_for(
    application: &Application,
    id: &str,
    request: UpdateMistakeRequest,
) -> Result<MistakeItem, CommandError> {
    learning(application)?
        .update_mistake(id, request)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn mistake_update(
    state: State<'_, DesktopState>,
    id: String,
    request: UpdateMistakeRequest,
) -> Result<MistakeItem, CommandError> {
    mistake_update_for(state.application(), &id, request).await
}
pub async fn favorites_list_for(
    application: &Application,
    request: FavoriteFilter,
) -> Result<PracticePage<FavoriteItem>, CommandError> {
    learning(application)?
        .list_favorites(request)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn favorites_list(
    state: State<'_, DesktopState>,
    request: FavoriteFilter,
) -> Result<PracticePage<FavoriteItem>, CommandError> {
    favorites_list_for(state.application(), request).await
}
pub async fn favorite_create_for(
    application: &Application,
    request: CreateFavoriteRequest,
) -> Result<FavoriteItem, CommandError> {
    learning(application)?
        .create_favorite(request)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn favorite_create(
    state: State<'_, DesktopState>,
    request: CreateFavoriteRequest,
) -> Result<FavoriteItem, CommandError> {
    favorite_create_for(state.application(), request).await
}
pub async fn favorite_update_for(
    application: &Application,
    id: &str,
    request: UpdateFavoriteRequest,
) -> Result<FavoriteItem, CommandError> {
    learning(application)?
        .update_favorite(id, request)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn favorite_update(
    state: State<'_, DesktopState>,
    id: String,
    request: UpdateFavoriteRequest,
) -> Result<FavoriteItem, CommandError> {
    favorite_update_for(state.application(), &id, request).await
}
pub async fn reviews_list_for(
    application: &Application,
    request: ReviewFilter,
) -> Result<PracticePage<ReviewItem>, CommandError> {
    learning(application)?
        .list_reviews(request)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn reviews_list(
    state: State<'_, DesktopState>,
    request: ReviewFilter,
) -> Result<PracticePage<ReviewItem>, CommandError> {
    reviews_list_for(state.application(), request).await
}
pub async fn review_summary_for(application: &Application) -> Result<ReviewSummary, CommandError> {
    learning(application)?
        .review_summary()
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn review_summary(state: State<'_, DesktopState>) -> Result<ReviewSummary, CommandError> {
    review_summary_for(state.application()).await
}
pub async fn review_get_for(
    application: &Application,
    id: &str,
) -> Result<ReviewDetail, CommandError> {
    learning(application)?
        .get_review(id)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn review_get(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<ReviewDetail, CommandError> {
    review_get_for(state.application(), &id).await
}
pub async fn review_events_for(
    application: &Application,
    id: &str,
) -> Result<PracticePage<ReviewEventView>, CommandError> {
    learning(application)?
        .list_review_events(ReviewEventFilter {
            schedules: vec![id.to_owned()],
            ..ReviewEventFilter::default()
        })
        .await
        .map_err(learning_error)
}

#[tauri::command]
pub async fn review_events(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<PracticePage<ReviewEventView>, CommandError> {
    review_events_for(state.application(), &id).await
}
pub async fn reviews_events_all_for(
    application: &Application,
    request: ReviewEventFilter,
) -> Result<PracticePage<ReviewEventView>, CommandError> {
    learning(application)?
        .list_review_events(request)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn reviews_events_all(
    state: State<'_, DesktopState>,
    request: ReviewEventFilter,
) -> Result<PracticePage<ReviewEventView>, CommandError> {
    reviews_events_all_for(state.application(), request).await
}
pub async fn review_pause_for(
    application: &Application,
    id: &str,
) -> Result<ReviewItem, CommandError> {
    learning(application)?
        .pause_review(id)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn review_pause(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<ReviewItem, CommandError> {
    review_pause_for(state.application(), &id).await
}
pub async fn review_resume_for(
    application: &Application,
    id: &str,
) -> Result<ReviewItem, CommandError> {
    learning(application)?
        .resume_review(id)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn review_resume(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<ReviewItem, CommandError> {
    review_resume_for(state.application(), &id).await
}
pub async fn review_master_for(
    application: &Application,
    id: &str,
) -> Result<ReviewItem, CommandError> {
    learning(application)?
        .master_review(id)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn review_master(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<ReviewItem, CommandError> {
    review_master_for(state.application(), &id).await
}
pub async fn review_reopen_for(
    application: &Application,
    id: &str,
) -> Result<ReviewItem, CommandError> {
    learning(application)?
        .reopen_review(id)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn review_reopen(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<ReviewItem, CommandError> {
    review_reopen_for(state.application(), &id).await
}
pub async fn review_create_session_for(
    application: &Application,
    request: CreateReviewSessionRequest,
    idempotency_key: Option<String>,
) -> Result<ReviewSessionResult, CommandError> {
    learning(application)?
        .create_review_session(request, idempotency_key.as_deref())
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn review_create_session(
    state: State<'_, DesktopState>,
    request: CreateReviewSessionRequest,
    idempotency_key: Option<String>,
) -> Result<ReviewSessionResult, CommandError> {
    review_create_session_for(state.application(), request, idempotency_key).await
}
pub async fn exams_list_for(
    application: &Application,
    request: ExamFilter,
) -> Result<PracticePage<ExamSummary>, CommandError> {
    learning(application)?
        .list_exams(request)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn exams_list(
    state: State<'_, DesktopState>,
    request: ExamFilter,
) -> Result<PracticePage<ExamSummary>, CommandError> {
    exams_list_for(state.application(), request).await
}
pub async fn exam_get_for(application: &Application, id: &str) -> Result<ExamDetail, CommandError> {
    learning(application)?
        .get_exam(id)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn exam_get(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<ExamDetail, CommandError> {
    exam_get_for(state.application(), &id).await
}
pub async fn exam_create_for(
    application: &Application,
    request: CreateExamRequest,
    idempotency_key: Option<String>,
) -> Result<CreateExamResult, CommandError> {
    learning(application)?
        .create_exam(request, idempotency_key.as_deref())
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn exam_create(
    state: State<'_, DesktopState>,
    request: CreateExamRequest,
    idempotency_key: Option<String>,
) -> Result<CreateExamResult, CommandError> {
    exam_create_for(state.application(), request, idempotency_key).await
}
pub async fn exam_update_for(
    application: &Application,
    id: &str,
    request: UpdateExamRequest,
) -> Result<ExamDetail, CommandError> {
    learning(application)?
        .update_exam(id, request)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn exam_update(
    state: State<'_, DesktopState>,
    id: String,
    request: UpdateExamRequest,
) -> Result<ExamDetail, CommandError> {
    exam_update_for(state.application(), &id, request).await
}
pub async fn exam_archive_for(
    application: &Application,
    id: &str,
) -> Result<ExamSummary, CommandError> {
    learning(application)?
        .archive_exam(id)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn exam_archive(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<ExamSummary, CommandError> {
    exam_archive_for(state.application(), &id).await
}
pub async fn exam_restore_for(
    application: &Application,
    id: &str,
) -> Result<ExamSummary, CommandError> {
    learning(application)?
        .restore_exam(id)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn exam_restore(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<ExamSummary, CommandError> {
    exam_restore_for(state.application(), &id).await
}
pub async fn exam_publish_for(
    application: &Application,
    id: &str,
) -> Result<ExamSummary, CommandError> {
    learning(application)?
        .publish_exam(id)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn exam_publish(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<ExamSummary, CommandError> {
    exam_publish_for(state.application(), &id).await
}
pub async fn exam_start_attempt_for(
    application: &Application,
    id: &str,
    request: Option<StartExamRequest>,
    idempotency_key: Option<String>,
) -> Result<StartExamResult, CommandError> {
    learning(application)?
        .start_exam_attempt(id, request.unwrap_or_default(), idempotency_key.as_deref())
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn exam_start_attempt(
    state: State<'_, DesktopState>,
    id: String,
    request: Option<StartExamRequest>,
    idempotency_key: Option<String>,
) -> Result<StartExamResult, CommandError> {
    exam_start_attempt_for(state.application(), &id, request, idempotency_key).await
}
pub async fn exam_list_attempts_for(
    application: &Application,
    request: ExamAttemptFilter,
) -> Result<PracticePage<ExamAttemptSummary>, CommandError> {
    learning(application)?
        .list_exam_attempts(request)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn exam_list_attempts(
    state: State<'_, DesktopState>,
    request: ExamAttemptFilter,
) -> Result<PracticePage<ExamAttemptSummary>, CommandError> {
    exam_list_attempts_for(state.application(), request).await
}
pub async fn exam_get_attempt_for(
    application: &Application,
    id: &str,
) -> Result<ExamAttemptDetail, CommandError> {
    learning(application)?
        .get_exam_attempt(id)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn exam_get_attempt(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<ExamAttemptDetail, CommandError> {
    exam_get_attempt_for(state.application(), &id).await
}
pub async fn exam_submit_attempt_for(
    application: &Application,
    id: &str,
    idempotency_key: Option<String>,
) -> Result<SubmitExamResult, CommandError> {
    learning(application)?
        .submit_exam_attempt(id, idempotency_key.as_deref())
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn exam_submit_attempt(
    state: State<'_, DesktopState>,
    id: String,
    idempotency_key: Option<String>,
) -> Result<SubmitExamResult, CommandError> {
    exam_submit_attempt_for(state.application(), &id, idempotency_key).await
}
pub async fn statistics_overview_for(
    application: &Application,
    request: StatsQuery,
) -> Result<StatsOverview, CommandError> {
    learning(application)?
        .stats_overview(request)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn statistics_overview(
    state: State<'_, DesktopState>,
    request: StatsQuery,
) -> Result<StatsOverview, CommandError> {
    statistics_overview_for(state.application(), request).await
}
pub async fn statistics_trends_for(
    application: &Application,
    request: StatsTrendsQuery,
) -> Result<StatsTrends, CommandError> {
    learning(application)?
        .stats_trends(request)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn statistics_trends(
    state: State<'_, DesktopState>,
    request: StatsTrendsQuery,
) -> Result<StatsTrends, CommandError> {
    statistics_trends_for(state.application(), request).await
}
pub async fn statistics_knowledge_points_for(
    application: &Application,
    request: StatsQuery,
) -> Result<StatsKnowledgePoints, CommandError> {
    learning(application)?
        .stats_knowledge_points(request)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn statistics_knowledge_points(
    state: State<'_, DesktopState>,
    request: StatsQuery,
) -> Result<StatsKnowledgePoints, CommandError> {
    statistics_knowledge_points_for(state.application(), request).await
}
pub async fn statistics_mistakes_for(
    application: &Application,
    request: StatsQuery,
) -> Result<StatsMistakeDistribution, CommandError> {
    learning(application)?
        .stats_mistakes(request)
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn statistics_mistakes(
    state: State<'_, DesktopState>,
    request: StatsQuery,
) -> Result<StatsMistakeDistribution, CommandError> {
    statistics_mistakes_for(state.application(), request).await
}
pub async fn statistics_rebuild_for(
    application: &Application,
) -> Result<StatsRebuildResult, CommandError> {
    learning(application)?
        .stats_rebuild()
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn statistics_rebuild(
    state: State<'_, DesktopState>,
) -> Result<StatsRebuildResult, CommandError> {
    statistics_rebuild_for(state.application()).await
}
pub async fn learning_settings_get_for(
    application: &Application,
) -> Result<LearningSettingsView, CommandError> {
    learning(application)?
        .learning_settings_view()
        .await
        .map_err(learning_error)
}
#[tauri::command]
pub async fn learning_settings_get(
    state: State<'_, DesktopState>,
) -> Result<LearningSettingsView, CommandError> {
    learning_settings_get_for(state.application()).await
}
pub async fn favorite_delete_for(
    application: &Application,
    id: &str,
) -> Result<DeletedPayload, CommandError> {
    learning(application)?
        .delete_favorite(id)
        .await
        .map_err(learning_error)?;
    Ok(DeletedPayload { deleted: true })
}

#[tauri::command]
pub async fn favorite_delete(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<DeletedPayload, CommandError> {
    favorite_delete_for(state.application(), &id).await
}

pub async fn learning_settings_update_for(
    application: &Application,
    request: UpdateLearningSettingsRequest,
) -> Result<LearningSettingsView, CommandError> {
    let service = learning(application)?;
    service
        .update_learning_settings(request)
        .await
        .map_err(learning_error)?;
    service
        .learning_settings_view()
        .await
        .map_err(learning_error)
}

#[tauri::command]
pub async fn learning_settings_update(
    state: State<'_, DesktopState>,
    request: UpdateLearningSettingsRequest,
) -> Result<LearningSettingsView, CommandError> {
    learning_settings_update_for(state.application(), request).await
}
