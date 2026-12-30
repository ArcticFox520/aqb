"""XLSX/JSON question import and export."""
from __future__ import annotations

import io
import json
from datetime import datetime, timezone
from pathlib import Path

from openpyxl import Workbook, load_workbook
from sqlalchemy import func, select
from sqlalchemy.orm import Session

from app.core.errors import AppError
from app.models import (
    Category,
    Document,
    KnowledgePoint,
    Question,
    QuestionBank,
    QuestionTag,
)
from app.services import question_bank_service, question_service

TYPE_ALIASES = {
    "single_choice": "single_choice",
    "single": "single_choice",
    "单选": "single_choice",
    "单选题": "single_choice",
    "multiple_choice": "multiple_choice",
    "multiple": "multiple_choice",
    "多选": "multiple_choice",
    "多选题": "multiple_choice",
    "true_false": "true_false",
    "判断": "true_false",
    "判断题": "true_false",
    "fill_blank": "fill_blank",
    "填空": "fill_blank",
    "填空题": "fill_blank",
    "short_answer": "short_answer",
    "简答": "short_answer",
    "简答题": "short_answer",
    "calculation": "calculation",
    "计算题": "calculation",
    "comprehensive": "comprehensive",
    "综合题": "comprehensive",
}
DIFFICULTY_ALIASES = {
    "easy": "easy",
    "简单": "easy",
    "medium": "medium",
    "中等": "medium",
    "hard": "hard",
    "困难": "hard",
}
XLSX_HEADERS = [
    "题目ID",
    "题库",
    "分类",
    "题型",
    "题干",
    "选项A",
    "选项B",
    "选项C",
    "选项D",
    "选项E",
    "选项F",
    "正确答案",
    "解析",
    "难度",
    "分值",
    "评分标准",
    "知识点",
    "标签",
    "来源资料标题",
    "来源页码",
    "审核状态",
    "创建时间",
    "版本号",
]


def _text(value) -> str:
    return "" if value is None else str(value).strip()


def _category_path(session: Session, category: Category | None) -> str:
    names = []
    seen: set[str] = set()
    current = category
    while current is not None and current.id not in seen:
        names.append(current.name)
        seen.add(current.id)
        current = session.get(Category, current.parent_id) if current.parent_id else None
    return "/".join(reversed(names))


def _category_by_path(
    session: Session, bank_id: str, path: str | None
) -> Category | None:
    raw = _text(path)
    if not raw:
        return None
    names = [part.strip() for part in raw.split("/") if part.strip()]
    if not names:
        return None
    parent_id = None
    current = None
    for name in names:
        current = session.scalar(
            select(Category).where(
                Category.bank_id == bank_id,
                Category.parent_id.is_(None)
                if parent_id is None
                else Category.parent_id == parent_id,
                Category.name == name,
                Category.deleted_at.is_(None),
            )
        )
        if current is None:
            raise ValueError(f"分类不存在: {raw}")
        parent_id = current.id
    return current


def _knowledge_by_path(
    session: Session, bank_id: str, path: str
) -> KnowledgePoint:
    names = [part.strip() for part in path.split("/") if part.strip()]
    if not names:
        raise ValueError("知识点名称不能为空")
    parent_id = None
    current = None
    for name in names:
        current = session.scalar(
            select(KnowledgePoint).where(
                KnowledgePoint.bank_id == bank_id,
                KnowledgePoint.parent_id.is_(None)
                if parent_id is None
                else KnowledgePoint.parent_id == parent_id,
                KnowledgePoint.name == name,
                KnowledgePoint.deleted_at.is_(None),
                KnowledgePoint.status == "active",
            )
        )
        if current is None:
            raise ValueError(f"知识点不存在: {path}")
        parent_id = current.id
    return current


def _tag_ids_for_names(session: Session, names: str | None) -> list[str]:
    raw = _text(names)
    if not raw:
        return []
    ids: list[str] = []
    for name in [part.strip() for part in raw.split(";") if part.strip()]:
        tag = session.scalar(
            select(QuestionTag).where(func.lower(QuestionTag.name) == name.lower())
        )
        if tag is None:
            tag = question_bank_service.create_tag(session, name=name)
        ids.append(tag.id)
    return ids


def _knowledge_ids_for_names(
    session: Session, bank_id: str, names: str | None
) -> list[str]:
    raw = _text(names)
    if not raw:
        return []
    ids = []
    for name in [part.strip() for part in raw.split(";") if part.strip()]:
        point = _knowledge_by_path(session, bank_id, name)
        ids.append(point.id)
    return ids


def _parse_json_cell(value, field: str):
    raw = _text(value)
    if not raw:
        return None
    try:
        return json.loads(raw)
    except (TypeError, ValueError) as exc:
        raise ValueError(f"{field} 不是有效 JSON") from exc


def _answer_for_import(question_type: str, value):
    raw = _text(value)
    if question_type == "true_false":
        lowered = raw.lower()
        if lowered in {"true", "1", "对", "正确", "yes"}:
            return True
        if lowered in {"false", "0", "错", "错误", "no"}:
            return False
        raise ValueError("判断题答案必须是 对/错/true/false")
    if question_type in {"single_choice", "multiple_choice"}:
        if question_type == "single_choice":
            if not raw:
                raise ValueError("选择题缺少正确答案")
            return raw
        values = [part.strip() for part in raw.replace(",", ";").split(";") if part.strip()]
        if not values:
            raise ValueError("选择题缺少正确答案")
        return values
    if question_type == "fill_blank":
        values = [part.strip() for part in raw.split(";") if part.strip()]
        if not values:
            raise ValueError("填空题缺少正确答案")
        return values
    return raw


def _row_from_xlsx(
    session: Session, bank_id: str, cells: dict[str, object]
) -> dict:
    type_value = TYPE_ALIASES.get(_text(cells.get("题型")).lower())
    if type_value is None:
        type_value = TYPE_ALIASES.get(_text(cells.get("题型")))
    if type_value is None:
        raise ValueError("非法题型")
    stem = _text(cells.get("题干"))
    if not stem:
        raise ValueError("题干不能为空")
    raw_type = _text(cells.get("题型"))
    options = []
    for key in ("A", "B", "C", "D", "E", "F"):
        text = _text(cells.get(f"选项{key}"))
        if text:
            options.append({"key": key, "text": text})
    answer = _answer_for_import(type_value, cells.get("正确答案"))
    reference_answer = answer if type_value in {
        "short_answer",
        "calculation",
        "comprehensive",
    } else None
    answer_json = None if reference_answer is not None else answer
    difficulty_raw = _text(cells.get("难度"))
    difficulty = DIFFICULTY_ALIASES.get(difficulty_raw.lower() if difficulty_raw else "")
    if difficulty is None:
        difficulty = DIFFICULTY_ALIASES.get(difficulty_raw, "medium")
    score_raw = _text(cells.get("分值"))
    try:
        score = float(score_raw) if score_raw else 1.0
    except ValueError as exc:
        raise ValueError("分值必须是数字") from exc
    category = _category_by_path(session, bank_id, _text(cells.get("分类")))
    knowledge_ids = _knowledge_ids_for_names(
        session, bank_id, _text(cells.get("知识点"))
    )
    tag_ids = _tag_ids_for_names(session, _text(cells.get("标签")))
    rubric = _parse_json_cell(cells.get("评分标准"), "评分标准")
    pages_raw = _text(cells.get("来源页码"))
    pages = []
    if pages_raw:
        try:
            pages = [int(part.strip()) for part in pages_raw.split(",") if part.strip()]
        except ValueError as exc:
            raise ValueError("来源页码必须是逗号分隔的整数") from exc
    return {
        "bank_id": bank_id,
        "category_id": category.id if category else None,
        "type": type_value,
        "stem": stem,
        "options": options or None,
        "answer_json": answer_json,
        "reference_answer": reference_answer,
        "explanation": _text(cells.get("解析")) or None,
        "difficulty": difficulty,
        "default_score": score,
        "scoring_rubric": rubric,
        "knowledge_point_ids": knowledge_ids,
        "tag_ids": tag_ids,
        "source_page_numbers": pages or None,
        "source_excerpt": None,
    }


def _xlsx_records(
    session: Session, bank_id: str, content: bytes
) -> list[tuple[int, dict | Exception]]:
    workbook = load_workbook(io.BytesIO(content), read_only=True, data_only=True)
    try:
        sheet = workbook.active
        rows = sheet.iter_rows(values_only=True)
        try:
            headers = [_text(value) for value in next(rows)]
        except StopIteration:
            return []
        records: list[tuple[int, dict | Exception]] = []
        for row_number, values in enumerate(rows, start=2):
            if not any(value is not None and str(value).strip() for value in values):
                continue
            cells = dict(zip(headers, values))
            try:
                records.append((row_number, _row_from_xlsx(session, bank_id, cells)))
            except Exception as exc:
                records.append((row_number, exc))
        return records
    finally:
        workbook.close()


def _json_records(
    bank_id: str, content: bytes
) -> list[tuple[int, dict | Exception]]:
    try:
        data = json.loads(content.decode("utf-8-sig"))
    except (UnicodeDecodeError, ValueError) as exc:
        raise ValueError("导入文件不是有效 JSON") from exc
    if isinstance(data, dict):
        data = data.get("questions") or data.get("items")
    if not isinstance(data, list):
        raise ValueError("JSON 导入必须是题目对象数组")
    records: list[tuple[int, dict | Exception]] = []
    for index, item in enumerate(data, start=1):
        if not isinstance(item, dict):
            records.append((index, ValueError("题目记录必须是对象")))
            continue
        payload = dict(item)
        payload["bank_id"] = bank_id
        records.append((index, payload))
    return records


def import_questions(
    session: Session,
    *,
    bank_id: str,
    filename: str,
    content: bytes,
    check_cancelled=None,
) -> dict:
    question_bank_service.get_bank_or_404(session, bank_id)
    suffix = Path(filename).suffix.lower()
    if suffix == ".json":
        records = _json_records(bank_id, content)
    elif suffix == ".xlsx":
        records = _xlsx_records(session, bank_id, content)
    else:
        raise ValueError("导入仅支持 .json 或 .xlsx")
    imported = 0
    failed = 0
    errors = []
    for row, payload in records:
        if check_cancelled is not None:
            check_cancelled()
        if isinstance(payload, Exception):
            failed += 1
            errors.append({"row": row, "message": str(payload)})
            continue
        try:
            question_service.create_question(
                session,
                payload,
                review_status="approved",
                created_via="import",
                change_type="import",
            )
            imported += 1
        except AppError as exc:
            session.rollback()
            failed += 1
            errors.append({"row": row, "message": exc.message})
        except Exception as exc:
            session.rollback()
            failed += 1
            errors.append({"row": row, "message": str(exc) or "导入失败"})
    return {"imported": imported, "failed": failed, "errors": errors}


def _option_map(options: list[dict] | None) -> dict[str, str]:
    result = {}
    for option in options or []:
        key = str(option.get("key") or "")
        if key in {"A", "B", "C", "D", "E", "F"}:
            result[key] = str(option.get("text") or "")
    return result


def _answer_display(question: dict) -> str:
    question_type = question["type"]
    if question_type == "true_false":
        return "对" if question.get("answer_json") is True else "错"
    answer = question.get("answer_json")
    if isinstance(answer, list):
        return ";".join(str(item) for item in answer)
    if answer is not None:
        return str(answer)
    return question.get("reference_answer") or ""


def _export_row(
    session: Session,
    question: dict,
    banks: dict[str, str],
    categories: dict[str, str],
    documents: dict[str, str],
) -> dict:
    knowledge_ids = question.get("knowledge_point_ids") or []
    knowledge_labels = []
    for point_id in knowledge_ids:
        point = session.get(KnowledgePoint, point_id)
        knowledge_labels.append(
            f"{point.name}({point_id})" if point is not None else point_id
        )
    tag_labels = []
    for tag_id in question.get("tag_ids") or []:
        tag = session.get(QuestionTag, tag_id)
        tag_labels.append(tag.name if tag is not None else tag_id)
    snapshot = question.get("source_snapshot") or {}
    source_title = snapshot.get("title") or documents.get(
        question.get("source_document_id") or "", ""
    )
    category_path = categories.get(question.get("category_id") or "", "")
    options = _option_map(question.get("options"))
    created = datetime.fromtimestamp(
        (question.get("created_at") or 0) / 1000, tz=timezone.utc
    ).isoformat()
    display = {
        "题目ID": question.get("id"),
        "题库": banks.get(question.get("bank_id") or "", ""),
        "分类": category_path,
        "题型": question.get("type"),
        "题干": question.get("stem"),
        "选项A": options.get("A", ""),
        "选项B": options.get("B", ""),
        "选项C": options.get("C", ""),
        "选项D": options.get("D", ""),
        "选项E": options.get("E", ""),
        "选项F": options.get("F", ""),
        "正确答案": _answer_display(question),
        "解析": question.get("explanation") or "",
        "难度": question.get("difficulty"),
        "分值": question.get("default_score"),
        "评分标准": json.dumps(
            question.get("scoring_rubric"), ensure_ascii=False
        )
        if question.get("scoring_rubric") is not None
        else "",
        "知识点": ";".join(knowledge_labels),
        "标签": ";".join(tag_labels),
        "来源资料标题": source_title or "",
        "来源页码": ",".join(
            str(number) for number in (question.get("source_page_numbers") or [])
        ),
        "审核状态": question.get("review_status"),
        "创建时间": created,
        "版本号": question.get("current_version_no"),
    }
    display.update(
        {
            "id": question.get("id"),
            "bank_id": question.get("bank_id"),
            "category_id": question.get("category_id"),
            "type": question.get("type"),
            "stem": question.get("stem"),
            "options": question.get("options"),
            "answer_json": question.get("answer_json"),
            "reference_answer": question.get("reference_answer"),
            "explanation": question.get("explanation"),
            "difficulty": question.get("difficulty"),
            "default_score": question.get("default_score"),
            "scoring_rubric": question.get("scoring_rubric"),
            "knowledge_point_ids": knowledge_ids,
            "knowledge_points": knowledge_labels,
            "tag_ids": question.get("tag_ids") or [],
            "tags": tag_labels,
            "source_document_id": question.get("source_document_id"),
            "source_page_numbers": question.get("source_page_numbers") or [],
            "source_excerpt": question.get("source_excerpt"),
            "review_status": question.get("review_status"),
            "status": question.get("status"),
            "ai_generated": question.get("ai_generated"),
            "current_version_no": question.get("current_version_no"),
            "created_at": question.get("created_at"),
            "updated_at": question.get("updated_at"),
        }
    )
    return display


def export_questions(
    session: Session, filters: dict, fmt: str = "xlsx"
) -> tuple[bytes, str, str]:
    file_format = (fmt or "xlsx").lower()
    if file_format not in {"xlsx", "json"}:
        raise ValueError("导出格式仅支持 xlsx 或 json")
    all_questions = []
    page = 1
    while True:
        rows, total = question_service.list_questions(
            session,
            page=page,
            page_size=500,
            **filters,
        )
        all_questions.extend(rows)
        if len(all_questions) >= total or not rows:
            break
        page += 1
    details = question_service.serialize_questions(session, all_questions, detail=True)
    banks = {
        bank.id: bank.name
        for bank in session.scalars(select(QuestionBank)).all()
    }
    categories = {
        category.id: _category_path(session, category)
        for category in session.scalars(select(Category)).all()
    }
    documents = {
        document.id: document.title
        for document in session.scalars(select(Document)).all()
    }
    rows = [
        _export_row(session, question, banks, categories, documents)
        for question in details
    ]
    timestamp = datetime.now().strftime("%Y%m%d-%H%M%S")
    if file_format == "json":
        filename = f"questions-{timestamp}.json"
        return (
            json.dumps(rows, ensure_ascii=False, indent=2).encode("utf-8"),
            filename,
            "application/json",
        )
    workbook = Workbook()
    sheet = workbook.active
    sheet.title = "题目"
    sheet.append(XLSX_HEADERS)
    for row in rows:
        sheet.append([row.get(header) for header in XLSX_HEADERS])
    buffer = io.BytesIO()
    workbook.save(buffer)
    return (
        buffer.getvalue(),
        f"questions-{timestamp}.xlsx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    )
