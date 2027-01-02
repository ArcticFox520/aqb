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
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .create_practice(request, idempotency_key.as_deref())
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
#[tauri::command(rename_all = "snake_case")]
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
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .save_answer(id, request)
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .submit_practice(id, request, idempotency_key.as_deref())
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .pause_session(id)
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .resume_session(id)
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .finish_session(id, request)
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .upload_attachments(id, request)
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .reorder_attachments(id, request)
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .process_attachment(id, attachment_id, request)
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .delete_attachment(id, attachment_id)
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .trigger_recognition(id, request)
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .confirm_recognition(id, request)
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
#[tauri::command(rename_all = "snake_case")]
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
#[tauri::command(rename_all = "snake_case")]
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
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .confirm_grading(id, idempotency_key.as_deref())
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .adjust_grading(id, request, idempotency_key.as_deref())
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .reject_grading(id, request, idempotency_key.as_deref())
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .regrade_grading(id, idempotency_key.as_deref())
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .batch_confirm_gradings(request)
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .update_mistake(id, request)
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .create_favorite(request)
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .update_favorite(id, request)
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
#[tauri::command(rename_all = "snake_case")]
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
#[tauri::command(rename_all = "snake_case")]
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
#[tauri::command(rename_all = "snake_case")]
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

#[tauri::command(rename_all = "snake_case")]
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
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .pause_review(id)
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .resume_review(id)
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .master_review(id)
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .reopen_review(id)
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .create_review_session(request, idempotency_key.as_deref())
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
#[tauri::command(rename_all = "snake_case")]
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
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .create_exam(request, idempotency_key.as_deref())
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .update_exam(id, request)
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .archive_exam(id)
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .restore_exam(id)
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .publish_exam(id)
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .start_exam_attempt(id, request.unwrap_or_default(), idempotency_key.as_deref())
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
#[tauri::command(rename_all = "snake_case")]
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
#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .submit_exam_attempt(id, idempotency_key.as_deref())
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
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
#[tauri::command(rename_all = "snake_case")]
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
#[tauri::command(rename_all = "snake_case")]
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
#[tauri::command(rename_all = "snake_case")]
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
#[tauri::command(rename_all = "snake_case")]
pub async fn statistics_mistakes(
    state: State<'_, DesktopState>,
    request: StatsQuery,
) -> Result<StatsMistakeDistribution, CommandError> {
    statistics_mistakes_for(state.application(), request).await
}
pub async fn statistics_rebuild_for(
    application: &Application,
) -> Result<StatsRebuildResult, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .stats_rebuild()
        .await
        .map_err(learning_error)
}
#[tauri::command(rename_all = "snake_case")]
pub async fn statistics_rebuild(
    state: State<'_, DesktopState>,
) -> Result<StatsRebuildResult, CommandError> {
    statistics_rebuild_for(state.application()).await
}
pub async fn learning_settings_get_for(
    application: &Application,
) -> Result<LearningSettingsView, CommandError> {
    application
        .settings()
        .map_err(CommandError::from)?
        .learning_settings_view()
        .await
        .map_err(CommandError::from)
}
#[tauri::command(rename_all = "snake_case")]
pub async fn learning_settings_get(
    state: State<'_, DesktopState>,
) -> Result<LearningSettingsView, CommandError> {
    learning_settings_get_for(state.application()).await
}
pub async fn favorite_delete_for(
    application: &Application,
    id: &str,
) -> Result<DeletedPayload, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    learning(application)?
        .delete_favorite(id)
        .await
        .map_err(learning_error)?;
    Ok(DeletedPayload { deleted: true })
}

#[tauri::command(rename_all = "snake_case")]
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
    let _write_guard = crate::commands::write_guard(application).await?;
    let service = application.settings().map_err(CommandError::from)?;
    service
        .update_learning_settings(request, "desktop")
        .await
        .map_err(CommandError::from)?;
    service
        .learning_settings_view()
        .await
        .map_err(CommandError::from)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn learning_settings_update(
    state: State<'_, DesktopState>,
    request: UpdateLearningSettingsRequest,
) -> Result<LearningSettingsView, CommandError> {
    learning_settings_update_for(state.application(), request).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use aqb_domain::content::{
        Difficulty, QuestionOption, QuestionSource, QuestionType, QuestionVersionSnapshot,
    };
    use aqb_infrastructure::{DataPaths, Database};
    use serde_json::json;
    use tauri::test::INVOKE_KEY;
    use tauri::webview::InvokeRequest;
    use tempfile::tempdir;

    fn invoke(
        webview: &tauri::WebviewWindow<tauri::test::MockRuntime>,
        cmd: &str,
        body: serde_json::Value,
    ) -> Result<serde_json::Value, serde_json::Value> {
        tauri::test::get_ipc_response(
            webview,
            InvokeRequest {
                cmd: cmd.into(),
                callback: tauri::ipc::CallbackFn(0),
                error: tauri::ipc::CallbackFn(1),
                url: if cfg!(any(windows, target_os = "android")) {
                    "http://tauri.localhost"
                } else {
                    "tauri://localhost"
                }
                .parse()
                .expect("url"),
                body: tauri::ipc::InvokeBody::Json(body),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.to_string(),
            },
        )
        .map(|body| body.deserialize::<serde_json::Value>().expect("json body"))
    }

    async fn seed(root: &std::path::Path) {
        let paths = DataPaths::new(root);
        paths.ensure().expect("paths");
        let database = Database::connect(&paths.database_path())
            .await
            .expect("connect");
        database.migrate().await.expect("migrate");
        sqlx::query(
            "INSERT INTO question_banks (id, name, sort_order, status, created_at, updated_at) \
             VALUES ('bank-1', 'Bank', 0, 'active', 1, 1)",
        )
        .execute(database.pool())
        .await
        .expect("bank");
        let options = vec![
            QuestionOption {
                key: "A".to_owned(),
                text: "A".to_owned(),
            },
            QuestionOption {
                key: "B".to_owned(),
                text: "B".to_owned(),
            },
        ];
        let snapshot = QuestionVersionSnapshot {
            snapshot_version: 1,
            bank_id: "bank-1".to_owned(),
            category_id: None,
            question_type: QuestionType::SingleChoice,
            stem: "stem q1".to_owned(),
            options: options.clone(),
            answer_json: Some(json!("A")),
            reference_answer: None,
            explanation: None,
            difficulty: Difficulty::Medium,
            default_score: 5.0,
            scoring_rubric: Vec::new(),
            knowledge_points: Vec::new(),
            tags: Vec::new(),
            source: QuestionSource::default(),
        };
        sqlx::query(
            "INSERT INTO questions \
             (id, bank_id, type, stem, options_json, answer_json, difficulty, default_score, \
              review_status, status, created_via, ai_generated, current_version_no, created_at, updated_at) \
             VALUES ('q1', 'bank-1', 'single_choice', 'stem q1', ?, '\"A\"', 'medium', 5.0, \
              'approved', 'active', 'manual', 0, 1, 1, 1)",
        )
        .bind(serde_json::to_string(&options).expect("options"))
        .execute(database.pool())
        .await
        .expect("question");
        sqlx::query(
            "INSERT INTO question_versions \
             (id, question_id, version_no, snapshot_json, snapshot_version, change_type, created_at) \
             VALUES ('q1-v1', 'q1', 1, ?, 1, 'create', 1)",
        )
        .bind(serde_json::to_string(&snapshot).expect("snapshot"))
        .execute(database.pool())
        .await
        .expect("version");
    }

    #[test]
    fn learning_commands_accept_snake_case_arguments_and_idempotency_keys() {
        let temp = tempdir().expect("tempdir");
        let root = temp.path().join("com.aqb.next");
        tauri::async_runtime::block_on(seed(&root));
        let state = crate::initialize_desktop_state(&root).expect("desktop state");
        let app = tauri::test::mock_builder()
            .manage(state)
            .invoke_handler(tauri::generate_handler![
                practice_create,
                practice_process_attachment,
                learning_attachment_content
            ])
            .build(tauri::generate_context!())
            .expect("mock app");
        let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .expect("webview");

        let content = invoke(
            &webview,
            "learning_attachment_content",
            json!({"attachment_id": "missing-attachment"}),
        );
        let content_error = content.expect_err("missing attachment");
        assert!(
            !content_error.to_string().contains("attachmentId"),
            "attachment_id was not accepted: {content_error}"
        );
        assert!(
            content_error.to_string().contains("附件不存在"),
            "unexpected error: {content_error}"
        );

        let processed = invoke(
            &webview,
            "practice_process_attachment",
            json!({"id": "missing-answer", "request": {}, "attachment_id": "missing-attachment"}),
        );
        let processed_error = processed.expect_err("missing answer");
        assert!(
            !processed_error.to_string().contains("attachmentId"),
            "attachment_id was not accepted: {processed_error}"
        );

        let request = json!({
            "request": {
                "mode": "custom",
                "bank_id": "bank-1",
                "count": 1,
                "question_ids": ["q1"],
                "title": "IPC"
            },
            "idempotency_key": "ipc-create"
        });
        let first =
            invoke(&webview, "practice_create", request.clone()).expect("first create succeeds");
        let second = invoke(&webview, "practice_create", request).expect("replay succeeds");
        assert_eq!(first["created"], json!(true), "first: {first}");
        assert_eq!(second["created"], json!(false), "second: {second}");
        assert_eq!(first["session"]["id"], second["session"]["id"]);
    }
}
