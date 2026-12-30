"""AI provider, model, capability and purpose-binding endpoints."""
from __future__ import annotations

from fastapi import APIRouter, Body, Depends, Query, Request
from pydantic import BaseModel, Field
from sqlalchemy.orm import Session

from app.api.deps import get_db
from app.core.errors import UnavailableError
from app.core.responses import success_response
from app.core.secrets import SecretError
from app.models import AiProvider
from app.services import ai_service

router = APIRouter(prefix="/ai", tags=["ai"])


class ProviderCreate(BaseModel):
    name: str
    base_url: str
    api_key: str | None = None
    timeout_seconds: float = 60.0
    max_retries: int = 2
    custom_headers: dict[str, str] | None = None
    enabled: bool = True


class ProviderUpdate(BaseModel):
    name: str | None = None
    base_url: str | None = None
    api_key: str | None = None
    timeout_seconds: float | None = None
    max_retries: int | None = None
    custom_headers: dict[str, str] | None = None
    enabled: bool | None = None


class ModelCreate(BaseModel):
    provider_id: str
    model_name: str
    display_name: str | None = None
    context_window: int | None = None
    max_output_tokens: int | None = None
    default_temperature: float | None = None
    capabilities: dict[str, object] | None = None
    enabled: bool = True


class ModelUpdate(BaseModel):
    provider_id: str | None = None
    model_name: str | None = None
    display_name: str | None = None
    context_window: int | None = None
    max_output_tokens: int | None = None
    default_temperature: float | None = None
    capabilities: dict[str, object] | None = None
    enabled: bool | None = None


class BindingsUpdate(BaseModel):
    bindings: dict[str, str | None]


class AITestRequest(BaseModel):
    provider_id: str
    model_id: str | None = None
    checks: list[str] = Field(default_factory=lambda: ["connectivity"])


@router.get("/providers")
def list_providers(
    request: Request,
    enabled: bool | None = Query(default=None),
    session: Session = Depends(get_db),
):
    providers = ai_service.list_providers(session, enabled=enabled)
    return success_response(
        request,
        {
            "items": [ai_service.serialize_provider(item) for item in providers],
            "total": len(providers),
        },
    )


@router.post("/providers", status_code=201)
def create_provider(
    request: Request,
    body: ProviderCreate,
    session: Session = Depends(get_db),
):
    try:
        provider = ai_service.create_provider(
            session,
            request.app.state.settings,
            name=body.name,
            base_url=body.base_url,
            api_key=body.api_key,
            timeout_seconds=body.timeout_seconds,
            max_retries=body.max_retries,
            custom_headers=body.custom_headers,
            enabled=body.enabled,
        )
    except SecretError as exc:
        raise UnavailableError("密钥存储不可用，请检查主密钥配置") from exc
    return success_response(
        request,
        ai_service.serialize_provider(provider),
        status_code=201,
    )


@router.put("/providers/{provider_id}")
def update_provider(
    request: Request,
    provider_id: str,
    body: ProviderUpdate,
    session: Session = Depends(get_db),
):
    provider = ai_service.get_provider_or_404(session, provider_id)
    fields = body.model_dump(exclude_unset=True, exclude={"api_key"})
    provided = "api_key" in body.model_fields_set
    try:
        provider = ai_service.update_provider(
            session,
            request.app.state.settings,
            provider,
            fields=fields,
            api_key=body.api_key,
            api_key_provided=provided,
        )
    except SecretError as exc:
        raise UnavailableError("密钥存储不可用，请检查主密钥配置") from exc
    return success_response(request, ai_service.serialize_provider(provider))


@router.delete("/providers/{provider_id}")
def delete_provider(
    request: Request,
    provider_id: str,
    force: bool = Query(default=False),
    session: Session = Depends(get_db),
):
    provider = ai_service.get_provider_or_404(session, provider_id)
    try:
        ai_service.delete_provider(
            session, request.app.state.settings, provider, force=force
        )
    except SecretError as exc:
        raise UnavailableError("密钥存储不可用，请检查主密钥配置") from exc
    return success_response(request, {"deleted": True})


@router.get("/models")
def list_models(
    request: Request,
    provider_id: str | None = Query(default=None),
    enabled: bool | None = Query(default=None),
    session: Session = Depends(get_db),
):
    models = ai_service.list_models(session, provider_id=provider_id, enabled=enabled)
    providers = {
        provider.id: provider
        for provider in session.query(AiProvider).all()
    }
    return success_response(
        request,
        {
            "items": [
                ai_service.serialize_model(model, providers.get(model.provider_id))
                for model in models
            ],
            "total": len(models),
        },
    )


@router.post("/models", status_code=201)
def create_model(
    request: Request,
    body: ModelCreate,
    session: Session = Depends(get_db),
):
    model = ai_service.create_model(
        session,
        provider_id=body.provider_id,
        model_name=body.model_name,
        display_name=body.display_name,
        context_window=body.context_window,
        max_output_tokens=body.max_output_tokens,
        default_temperature=body.default_temperature,
        capabilities=body.capabilities,
        enabled=body.enabled,
    )
    provider = session.get(ai_service.AiProvider, model.provider_id)
    return success_response(
        request,
        ai_service.serialize_model(model, provider),
        status_code=201,
    )


@router.put("/models/{model_id}")
def update_model(
    request: Request,
    model_id: str,
    body: ModelUpdate,
    session: Session = Depends(get_db),
):
    model = ai_service.get_model_or_404(session, model_id)
    fields = body.model_dump(exclude_unset=True)
    model = ai_service.update_model(session, model, fields=fields)
    provider = session.get(ai_service.AiProvider, model.provider_id)
    return success_response(request, ai_service.serialize_model(model, provider))


@router.delete("/models/{model_id}")
def delete_model(
    request: Request,
    model_id: str,
    force: bool = Query(default=False),
    session: Session = Depends(get_db),
):
    model = ai_service.get_model_or_404(session, model_id)
    ai_service.delete_model(
        session, request.app.state.settings, model, force=force
    )
    return success_response(request, {"deleted": True})


@router.get("/bindings")
def get_bindings(request: Request, session: Session = Depends(get_db)):
    return success_response(request, ai_service.get_binding_payload(session))


@router.put("/bindings")
def put_bindings(
    request: Request, body: BindingsUpdate, session: Session = Depends(get_db)
):
    ai_service.set_bindings(session, body.bindings)
    return success_response(request, ai_service.get_binding_payload(session))


@router.post("/test")
def test_ai(
    request: Request,
    body: AITestRequest,
    session: Session = Depends(get_db),
):
    provider = ai_service.get_provider_or_404(session, body.provider_id)
    model = (
        ai_service.get_model_or_404(session, body.model_id)
        if body.model_id
        else None
    )
    result = ai_service.test_connection(
        session,
        request.app.state.settings,
        provider,
        model,
        body.checks,
        transport=getattr(request.app.state, "ai_transport", None),
    )
    return success_response(request, result)
