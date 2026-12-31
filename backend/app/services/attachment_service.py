"""Answer image attachments, processing and serialization."""
from __future__ import annotations

import hashlib
import io
import json
import mimetypes
import uuid
from pathlib import Path
from typing import Any

from PIL import Image, UnidentifiedImageError
from sqlalchemy import func, select
from sqlalchemy.orm import Session

from app.core.config import Settings
from app.core.errors import (
    BusinessValidationError,
    ConflictError,
    FileTooLargeError,
    NotFoundError,
    UnsupportedMediaError,
)
from app.core.settings_defs import DEFAULT_SETTINGS
from app.db.base import now_ms
from app.models import (
    AnswerAttachment,
    AnswerRecord,
    GradingAdjustment,
    GradingResult,
    QuestionVersion,
)
from app.services.settings_service import get_settings_map

ALLOWED_IMAGES = {
    "jpg": "JPEG",
    "jpeg": "JPEG",
    "png": "PNG",
    "webp": "WEBP",
    "bmp": "BMP",
    "tiff": "TIFF",
    "tif": "TIFF",
}
MIME_TYPES = {
    "JPEG": "image/jpeg",
    "PNG": "image/png",
    "WEBP": "image/webp",
    "BMP": "image/bmp",
    "TIFF": "image/tiff",
}


def _loads(raw: str | None) -> Any:
    if not raw:
        return None
    try:
        return json.loads(raw)
    except (TypeError, ValueError):
        return None


def get_answer_or_404(session: Session, answer_id: str) -> AnswerRecord:
    answer = session.get(AnswerRecord, answer_id)
    if answer is None:
        raise NotFoundError("作答记录不存在")
    return answer


def get_attachment_or_404(
    session: Session, answer_id: str, attachment_id: str
) -> AnswerAttachment:
    attachment = session.get(AnswerAttachment, attachment_id)
    if (
        attachment is None
        or attachment.answer_record_id != answer_id
        or attachment.deleted_at is not None
    ):
        raise NotFoundError("答案图片不存在")
    return attachment


def _ensure_draft(answer: AnswerRecord) -> None:
    if answer.status != "draft":
        raise ConflictError("提交后的答案不可修改图片")


def _validate_image(content: bytes, filename: str) -> tuple[str, str, Image.Image]:
    ext = Path(filename).suffix.lower().lstrip(".")
    if ext not in ALLOWED_IMAGES:
        raise UnsupportedMediaError("仅支持 jpg/jpeg/png/webp/bmp/tiff 图片")
    if not content:
        raise BusinessValidationError("图片文件为空")
    try:
        with Image.open(io.BytesIO(content)) as image:
            image.verify()
        image = Image.open(io.BytesIO(content))
        image.load()
    except (UnidentifiedImageError, OSError, ValueError) as exc:
        raise UnsupportedMediaError("文件不是有效图片") from exc
    expected = ALLOWED_IMAGES[ext]
    if image.format != expected:
        raise UnsupportedMediaError("图片扩展名与文件内容不一致")
    return ext, MIME_TYPES.get(image.format, "application/octet-stream"), image


def serialize_attachment(attachment: AnswerAttachment) -> dict[str, Any]:
    return {
        "id": attachment.id,
        "answer_record_id": attachment.answer_record_id,
        "sort_order": attachment.sort_order,
        "original_filename": attachment.original_filename,
        "original_relative_path": attachment.original_relative_path,
        "processed_relative_path": attachment.processed_relative_path,
        "mime_type": attachment.mime_type,
        "size_bytes": attachment.size_bytes,
        "sha256": attachment.sha256,
        "width": attachment.width,
        "height": attachment.height,
        "rotation_degrees": attachment.rotation_degrees,
        "crop_json": _loads(attachment.crop_json),
        "compress_json": _loads(attachment.compress_json),
        "recognized": attachment.recognition_source is not None,
        "recognition_status": attachment.recognition_status,
        "ocr_text": attachment.ocr_text,
        "recognition_source": attachment.recognition_source,
        "recognition_task_id": attachment.recognition_task_id,
        "created_at": attachment.created_at,
        "updated_at": attachment.updated_at,
    }


def _serialize_grading(grading: GradingResult | None) -> dict[str, Any] | None:
    if grading is None:
        return None
    return {
        "id": grading.id,
        "status": grading.status,
        "raw_score": grading.raw_score,
        "final_score": grading.final_score,
        "max_score": grading.max_score,
        "method": grading.method,
        "confidence": grading.confidence,
        "reason": grading.reason,
        "loss_reason": grading.loss_reason,
        "scoring_points": _loads(grading.scoring_points_json),
    }


def serialize_answer(session: Session, answer: AnswerRecord) -> dict[str, Any]:
    version = session.get(QuestionVersion, answer.question_version_id)
    snapshot = _loads(version.snapshot_json) if version is not None else {}
    attachments = list(
        session.scalars(
            select(AnswerAttachment)
            .where(
                AnswerAttachment.answer_record_id == answer.id,
                AnswerAttachment.deleted_at.is_(None),
            )
            .order_by(AnswerAttachment.sort_order, AnswerAttachment.created_at)
        ).all()
    )
    grading = session.scalar(
        select(GradingResult).where(
            GradingResult.answer_record_id == answer.id,
            GradingResult.is_current == 1,
        )
    )
    adjustments = list(
        session.scalars(
            select(GradingAdjustment)
            .where(GradingAdjustment.answer_record_id == answer.id)
            .order_by(GradingAdjustment.adjusted_at, GradingAdjustment.id)
        ).all()
    )
    return {
        "answer": {
            "id": answer.id,
            "session_id": answer.session_id,
            "question_id": answer.question_id,
            "question_version_id": answer.question_version_id,
            "question_index": answer.question_index,
            "attempt_no": answer.attempt_no,
            "status": answer.status,
            "answer_mode": answer.answer_mode,
            "answer_text": answer.answer_text,
            "answer_json": _loads(answer.answer_json),
            "recognition_status": answer.recognition_status,
            "recognized_text": answer.recognized_text,
            "recognition_task_id": answer.recognition_task_id,
            "is_latest": bool(answer.is_latest),
            "time_spent_ms": answer.time_spent_ms,
            "submitted_at": answer.submitted_at,
            "graded_at": answer.graded_at,
            "created_at": answer.created_at,
            "updated_at": answer.updated_at,
        },
        "question": {
            "type": snapshot.get("type"),
            "stem": snapshot.get("stem"),
            "options": snapshot.get("options"),
        },
        "attachments": [serialize_attachment(item) for item in attachments],
        "current_grading": _serialize_grading(grading),
        "adjustments": [
            {
                "id": item.id,
                "before_score": item.before_score,
                "after_score": item.after_score,
                "reason": item.reason,
                "adjusted_at": item.adjusted_at,
            }
            for item in adjustments
        ],
    }


def _save_original(settings: Settings, answer_id: str, ext: str, content: bytes) -> str:
    directory = settings.answers_dir / answer_id
    directory.mkdir(parents=True, exist_ok=True)
    filename = f"{uuid.uuid4().hex}.{ext}"
    target = directory / filename
    target.write_bytes(content)
    return f"{answer_id}/{filename}"


def upload_attachments(
    session: Session,
    answer: AnswerRecord,
    files: list[tuple[str, bytes]],
    settings: Settings,
) -> list[AnswerAttachment]:
    _ensure_draft(answer)
    settings_map = get_settings_map(session)
    max_mb = float(
        settings_map.get(
            "security.image_max_file_mb",
            DEFAULT_SETTINGS["security.image_max_file_mb"],
        )
    )
    max_bytes = int(max_mb * 1024 * 1024)
    next_order = int(
        session.scalar(
            select(func.coalesce(func.max(AnswerAttachment.sort_order), -1)).where(
                AnswerAttachment.answer_record_id == answer.id
            )
        )
        or -1
    ) + 1
    attachments = []
    now = now_ms()
    for index, (filename, content) in enumerate(files):
        if len(content) > max_bytes:
            raise FileTooLargeError(f"单张图片不能超过 {max_mb:g} MB")
        ext, mime_type, image = _validate_image(content, filename)
        relative = _save_original(settings, answer.id, ext, content)
        attachment = AnswerAttachment(
            answer_record_id=answer.id,
            sort_order=next_order + index,
            original_filename=Path(filename).name,
            original_relative_path=relative,
            mime_type=mime_type,
            size_bytes=len(content),
            sha256=hashlib.sha256(content).hexdigest(),
            width=image.width,
            height=image.height,
            recognition_status="none",
            created_at=now,
            updated_at=now,
        )
        session.add(attachment)
        attachments.append(attachment)
    session.commit()
    return attachments


def _processed_image(
    image: Image.Image,
    *,
    rotation_degrees: int,
    crop: dict[str, Any] | None,
    compress: dict[str, Any] | None,
) -> Image.Image:
    if rotation_degrees not in {0, 90, 180, 270}:
        raise BusinessValidationError("旋转角度必须是 0/90/180/270")
    result = image.copy()
    if crop is not None:
        if not isinstance(crop, dict):
            raise BusinessValidationError("裁剪参数不合法")
        try:
            x = int(crop["x"])
            y = int(crop["y"])
            width = int(crop["w"])
            height = int(crop["h"])
        except (KeyError, TypeError, ValueError) as exc:
            raise BusinessValidationError("裁剪参数不合法") from exc
        if width <= 0 or height <= 0 or x < 0 or y < 0 or x + width > result.width or y + height > result.height:
            raise BusinessValidationError("裁剪区域超出原图")
        result = result.crop((x, y, x + width, y + height))
    if rotation_degrees:
        result = result.rotate(-rotation_degrees, expand=True)
    if compress is not None:
        if not isinstance(compress, dict):
            raise BusinessValidationError("压缩参数不合法")
        try:
            max_side = int(compress.get("max_side", 0) or 0)
            quality = int(compress.get("quality", 80) or 80)
        except (TypeError, ValueError) as exc:
            raise BusinessValidationError("压缩参数不合法") from exc
        if max_side < 0 or not 1 <= quality <= 100:
            raise BusinessValidationError("压缩参数不合法")
        if max_side and max(result.size) > max_side:
            result.thumbnail((max_side, max_side))
    return result


def process_attachment(
    session: Session,
    answer: AnswerRecord,
    attachment: AnswerAttachment,
    *,
    settings: Settings,
    rotation_degrees: int = 0,
    crop: dict[str, Any] | None = None,
    compress: dict[str, Any] | None = None,
) -> AnswerAttachment:
    _ensure_draft(answer)
    original = settings.answers_dir / attachment.original_relative_path
    if not original.is_file():
        raise NotFoundError("原始图片不存在")
    with Image.open(original) as image:
        result = _processed_image(
            image,
            rotation_degrees=int(rotation_degrees or 0),
            crop=crop,
            compress=compress,
        )
        ext = ALLOWED_IMAGES.get(Path(attachment.original_relative_path).suffix.lower().lstrip("."), "png")
        directory = settings.answers_dir / answer.id
        directory.mkdir(parents=True, exist_ok=True)
        target = directory / f"{attachment.id}.processed.{ext}"
        save_kwargs: dict[str, Any] = {}
        if ext in {"jpg", "jpeg"}:
            save_kwargs["quality"] = int((compress or {}).get("quality", 80))
        result.save(target, format=ALLOWED_IMAGES.get(ext, "PNG"), **save_kwargs)
    attachment.processed_relative_path = f"{answer.id}/{target.name}"
    attachment.rotation_degrees = int(rotation_degrees or 0)
    attachment.crop_json = (
        json.dumps(crop, ensure_ascii=False) if crop is not None else None
    )
    attachment.compress_json = (
        json.dumps(compress, ensure_ascii=False) if compress is not None else None
    )
    attachment.updated_at = now_ms()
    session.commit()
    return attachment


def reorder_attachments(
    session: Session,
    answer: AnswerRecord,
    attachment_ids: list[str],
) -> None:
    _ensure_draft(answer)
    current = list(
        session.scalars(
            select(AnswerAttachment).where(
                AnswerAttachment.answer_record_id == answer.id,
                AnswerAttachment.deleted_at.is_(None),
            )
        ).all()
    )
    by_id = {item.id: item for item in current}
    if len(attachment_ids) != len(by_id) or set(attachment_ids) != set(by_id):
        raise BusinessValidationError("排序列表必须包含全部当前图片")
    for index, attachment_id in enumerate(attachment_ids):
        by_id[attachment_id].sort_order = index
        by_id[attachment_id].updated_at = now_ms()
    session.commit()


def delete_attachment(
    session: Session, answer: AnswerRecord, attachment: AnswerAttachment
) -> None:
    _ensure_draft(answer)
    attachment.deleted_at = now_ms()
    attachment.updated_at = now_ms()
    session.commit()


def file_path(
    settings: Settings, attachment: AnswerAttachment, variant: str
) -> Path:
    if variant not in {"original", "processed"}:
        raise BusinessValidationError("variant 只能是 original 或 processed")
    relative = (
        attachment.original_relative_path
        if variant == "original"
        else attachment.processed_relative_path
    )
    if not relative:
        raise NotFoundError("处理后的图片不存在")
    base = settings.answers_dir.resolve()
    path = (base / relative).resolve()
    if not path.is_relative_to(base) or not path.is_file():
        raise NotFoundError("图片不存在")
    return path


def media_type_for(path: Path) -> str:
    return mimetypes.guess_type(path.name)[0] or "application/octet-stream"
