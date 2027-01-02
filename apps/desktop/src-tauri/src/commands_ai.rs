//! Thin Tauri command adapter for Phase 4 AI provider, generation and review operations.

use std::collections::BTreeMap;

use aqb_application::ai::{
    AiBindingsView, AiModelView, AiProbeRequest, AiProbeResult, AiProviderView, AiService,
    AiUsageFilter, AiUsageView, CreateModel, CreateProvider, UpdateModel, UpdateProvider,
};
use aqb_application::content::{ContentService, Page, ReviewQuestion};
use aqb_application::generation::{
    CreateGeneration, CreateGenerationResult, CreateKnowledgeExtraction, GenerationDetailResponse,
    GenerationFilter, GenerationReviewResult, GenerationService, GenerationView,
};
use aqb_application::jobs::{JobError, JobService, JobView};
use aqb_application::Application;
use aqb_common::CommandError;
use aqb_domain::content::{Question, QuestionReviewEvent, ReviewAction};
use serde::Deserialize;
use tauri::State;

use crate::commands::{command_error, DesktopState};
use crate::commands_content::DeletedPayload;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct GenerationReviewInput {
    pub question_ids: Option<Vec<String>>,
    pub all: bool,
    pub reason: Option<String>,
}

fn ai(application: &Application) -> Result<&AiService, CommandError> {
    application.ai().map_err(CommandError::from)
}

fn generations(application: &Application) -> Result<&GenerationService, CommandError> {
    application.generations().map_err(CommandError::from)
}

fn content(application: &Application) -> Result<&ContentService, CommandError> {
    application.content().map_err(CommandError::from)
}

fn jobs(application: &Application) -> Result<&JobService, CommandError> {
    application.jobs().map_err(CommandError::from)
}

pub async fn list_ai_providers_for(
    application: &Application,
) -> Result<Vec<AiProviderView>, CommandError> {
    ai(application)?
        .list_providers()
        .await
        .map_err(command_error)
}

pub async fn get_ai_provider_for(
    application: &Application,
    id: &str,
) -> Result<AiProviderView, CommandError> {
    ai(application)?
        .get_provider(id)
        .await
        .map_err(command_error)
}

pub async fn create_ai_provider_for(
    application: &Application,
    request: CreateProvider,
) -> Result<AiProviderView, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    ai(application)?
        .create_provider(request)
        .await
        .map_err(command_error)
}

pub async fn update_ai_provider_for(
    application: &Application,
    id: &str,
    request: UpdateProvider,
) -> Result<AiProviderView, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    ai(application)?
        .update_provider(id, request)
        .await
        .map_err(command_error)
}

pub async fn delete_ai_provider_for(
    application: &Application,
    id: &str,
    force: bool,
) -> Result<DeletedPayload, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    ai(application)?
        .delete_provider(id, force)
        .await
        .map_err(command_error)?;
    Ok(DeletedPayload { deleted: true })
}

pub async fn test_ai_provider_for(
    application: &Application,
    id: &str,
    request: AiProbeRequest,
) -> Result<AiProbeResult, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    ai(application)?
        .test_provider(id, request)
        .await
        .map_err(command_error)
}

pub async fn list_ai_models_for(
    application: &Application,
    provider_id: Option<&str>,
) -> Result<Vec<AiModelView>, CommandError> {
    ai(application)?
        .list_models(provider_id)
        .await
        .map_err(command_error)
}

pub async fn get_ai_model_for(
    application: &Application,
    id: &str,
) -> Result<AiModelView, CommandError> {
    ai(application)?.get_model(id).await.map_err(command_error)
}

pub async fn create_ai_model_for(
    application: &Application,
    request: CreateModel,
) -> Result<AiModelView, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    ai(application)?
        .create_model(request)
        .await
        .map_err(command_error)
}

pub async fn update_ai_model_for(
    application: &Application,
    id: &str,
    request: UpdateModel,
) -> Result<AiModelView, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    ai(application)?
        .update_model(id, request)
        .await
        .map_err(command_error)
}

pub async fn delete_ai_model_for(
    application: &Application,
    id: &str,
    force: bool,
) -> Result<DeletedPayload, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    ai(application)?
        .delete_model(id, force)
        .await
        .map_err(command_error)?;
    Ok(DeletedPayload { deleted: true })
}

pub async fn get_ai_bindings_for(
    application: &Application,
) -> Result<AiBindingsView, CommandError> {
    ai(application)?.get_bindings().await.map_err(command_error)
}

pub async fn set_ai_bindings_for(
    application: &Application,
    bindings: BTreeMap<String, Option<String>>,
) -> Result<AiBindingsView, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    ai(application)?
        .set_bindings(bindings)
        .await
        .map_err(command_error)
}

pub async fn list_ai_usage_for(
    application: &Application,
    filter: AiUsageFilter,
) -> Result<Page<AiUsageView>, CommandError> {
    ai(application)?.usage(filter).await.map_err(command_error)
}

pub async fn create_knowledge_extraction_for(
    application: &Application,
    request: CreateKnowledgeExtraction,
) -> Result<CreateGenerationResult, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    generations(application)?
        .create_knowledge_extraction(request)
        .await
        .map_err(command_error)
}

pub async fn create_generation_for(
    application: &Application,
    request: CreateGeneration,
) -> Result<CreateGenerationResult, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    generations(application)?
        .create_generation(request)
        .await
        .map_err(command_error)
}

pub async fn list_generations_for(
    application: &Application,
    filter: GenerationFilter,
) -> Result<Page<GenerationView>, CommandError> {
    generations(application)?
        .list_generations(filter)
        .await
        .map_err(command_error)
}

pub async fn get_generation_for(
    application: &Application,
    id: &str,
) -> Result<GenerationDetailResponse, CommandError> {
    let detail = generations(application)?
        .get_generation(id)
        .await
        .map_err(command_error)?;
    let job = match detail.generation.job_id.as_deref() {
        Some(job_id) => match jobs(application)?.get(job_id).await {
            Ok(job) => Some(JobView::from(job)),
            Err(JobError::NotFound(_)) => None,
            Err(error) => return Err(command_error(error)),
        },
        None => None,
    };
    Ok(GenerationDetailResponse { detail, job })
}

pub async fn confirm_generation_for(
    application: &Application,
    generation_id: &str,
    request: GenerationReviewInput,
) -> Result<GenerationReviewResult, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    generations(application)?
        .review_generation(
            generation_id,
            ReviewAction::Confirm,
            request.question_ids,
            request.all,
            None,
        )
        .await
        .map_err(command_error)
}

pub async fn reject_generation_for(
    application: &Application,
    generation_id: &str,
    request: GenerationReviewInput,
) -> Result<GenerationReviewResult, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    generations(application)?
        .review_generation(
            generation_id,
            ReviewAction::Reject,
            request.question_ids,
            request.all,
            request.reason,
        )
        .await
        .map_err(command_error)
}

pub async fn review_question_for(
    application: &Application,
    id: &str,
    request: ReviewQuestion,
) -> Result<Question, CommandError> {
    let _write_guard = crate::commands::write_guard(application).await?;
    content(application)?
        .review_question(id, request)
        .await
        .map_err(command_error)
}

pub async fn list_question_reviews_for(
    application: &Application,
    id: &str,
) -> Result<Vec<QuestionReviewEvent>, CommandError> {
    content(application)?
        .list_review_events(id)
        .await
        .map_err(command_error)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_ai_providers(
    state: State<'_, DesktopState>,
) -> Result<Vec<AiProviderView>, CommandError> {
    list_ai_providers_for(state.application()).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_ai_provider(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<AiProviderView, CommandError> {
    get_ai_provider_for(state.application(), &id).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn create_ai_provider(
    state: State<'_, DesktopState>,
    request: CreateProvider,
) -> Result<AiProviderView, CommandError> {
    create_ai_provider_for(state.application(), request).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn update_ai_provider(
    state: State<'_, DesktopState>,
    id: String,
    request: UpdateProvider,
) -> Result<AiProviderView, CommandError> {
    update_ai_provider_for(state.application(), &id, request).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn delete_ai_provider(
    state: State<'_, DesktopState>,
    id: String,
    force: bool,
) -> Result<DeletedPayload, CommandError> {
    delete_ai_provider_for(state.application(), &id, force).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn test_ai_provider(
    state: State<'_, DesktopState>,
    id: String,
    request: AiProbeRequest,
) -> Result<AiProbeResult, CommandError> {
    test_ai_provider_for(state.application(), &id, request).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_ai_models(
    state: State<'_, DesktopState>,
    provider_id: Option<String>,
) -> Result<Vec<AiModelView>, CommandError> {
    list_ai_models_for(state.application(), provider_id.as_deref()).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_ai_model(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<AiModelView, CommandError> {
    get_ai_model_for(state.application(), &id).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn create_ai_model(
    state: State<'_, DesktopState>,
    request: CreateModel,
) -> Result<AiModelView, CommandError> {
    create_ai_model_for(state.application(), request).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn update_ai_model(
    state: State<'_, DesktopState>,
    id: String,
    request: UpdateModel,
) -> Result<AiModelView, CommandError> {
    update_ai_model_for(state.application(), &id, request).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn delete_ai_model(
    state: State<'_, DesktopState>,
    id: String,
    force: bool,
) -> Result<DeletedPayload, CommandError> {
    delete_ai_model_for(state.application(), &id, force).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_ai_bindings(
    state: State<'_, DesktopState>,
) -> Result<AiBindingsView, CommandError> {
    get_ai_bindings_for(state.application()).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn set_ai_bindings(
    state: State<'_, DesktopState>,
    bindings: BTreeMap<String, Option<String>>,
) -> Result<AiBindingsView, CommandError> {
    set_ai_bindings_for(state.application(), bindings).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_ai_usage(
    state: State<'_, DesktopState>,
    filter: AiUsageFilter,
) -> Result<Page<AiUsageView>, CommandError> {
    list_ai_usage_for(state.application(), filter).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn create_knowledge_extraction(
    state: State<'_, DesktopState>,
    request: CreateKnowledgeExtraction,
) -> Result<CreateGenerationResult, CommandError> {
    create_knowledge_extraction_for(state.application(), request).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn create_generation(
    state: State<'_, DesktopState>,
    request: CreateGeneration,
) -> Result<CreateGenerationResult, CommandError> {
    create_generation_for(state.application(), request).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_generations(
    state: State<'_, DesktopState>,
    filter: GenerationFilter,
) -> Result<Page<GenerationView>, CommandError> {
    list_generations_for(state.application(), filter).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_generation(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<GenerationDetailResponse, CommandError> {
    get_generation_for(state.application(), &id).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn confirm_generation(
    state: State<'_, DesktopState>,
    generation_id: String,
    request: GenerationReviewInput,
) -> Result<GenerationReviewResult, CommandError> {
    confirm_generation_for(state.application(), &generation_id, request).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn reject_generation(
    state: State<'_, DesktopState>,
    generation_id: String,
    request: GenerationReviewInput,
) -> Result<GenerationReviewResult, CommandError> {
    reject_generation_for(state.application(), &generation_id, request).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn review_question(
    state: State<'_, DesktopState>,
    id: String,
    request: ReviewQuestion,
) -> Result<Question, CommandError> {
    review_question_for(state.application(), &id, request).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn list_question_reviews(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<Vec<QuestionReviewEvent>, CommandError> {
    list_question_reviews_for(state.application(), &id).await
}
