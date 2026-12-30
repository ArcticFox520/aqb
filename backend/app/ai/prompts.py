"""Prompt construction and strict JSON extraction for AI content tasks."""
from __future__ import annotations

import json
import re
from dataclasses import dataclass


@dataclass(frozen=True)
class KnowledgeChunk:
    page_numbers: tuple[int, ...]
    text: str


def build_knowledge_chunks(
    pages: list[tuple[int, str]], max_chars: int
) -> list[KnowledgeChunk]:
    limit = max(500, int(max_chars))
    chunks: list[KnowledgeChunk] = []
    parts: list[str] = []
    numbers: list[int] = []
    size = 0

    def flush() -> None:
        nonlocal parts, numbers, size
        if parts:
            chunks.append(KnowledgeChunk(tuple(dict.fromkeys(numbers)), "\n\n".join(parts)))
        parts = []
        numbers = []
        size = 0

    for page_no, raw in pages:
        text = (raw or "").strip()
        if not text:
            continue
        for start in range(0, len(text), limit):
            piece = text[start : start + limit]
            marker = f"[第 {page_no} 页]\n"
            entry = marker + piece
            if parts and size + len(entry) > limit:
                flush()
            parts.append(entry)
            numbers.append(page_no)
            size += len(entry)
    flush()
    return chunks


def knowledge_extraction_messages(
    chunk: KnowledgeChunk, instructions: str | None
) -> list[dict[str, str]]:
    system = (
        "你是课程资料知识点提取助手。只返回一个 JSON 对象，结构必须为："
        '{"knowledge_points":[{"name":"知识点名称","description":"简要说明",'
        '"page_numbers":[1],"source_excerpt":"资料原文摘录"}]}。'
        "只使用输入文本中出现的页码，不要编造；没有可提取内容时返回 "
        '{"knowledge_points":[]}。不要输出 Markdown 代码块或额外文字。'
    )
    user = chunk.text
    if instructions and instructions.strip():
        user = f"用户补充要求：{instructions.strip()}\n\n{user}"
    return [
        {"role": "system", "content": system},
        {"role": "user", "content": user},
    ]


def build_generation_source(
    *,
    pages: list[tuple[int, str]],
    knowledge_points: list[dict],
    max_chars: int,
) -> tuple[str, list[int], bool]:
    limit = max(500, int(max_chars))
    parts: list[str] = []
    allowed_pages: set[int] = set()
    if knowledge_points:
        for point in knowledge_points:
            pages_value = point.get("source_page_numbers") or []
            allowed_pages.update(
                int(page) for page in pages_value if isinstance(page, int)
            )
            parts.append(
                "\n".join(
                    [
                        f"[知识点 {point.get('name') or ''}] id={point.get('id') or ''}",
                        f"说明：{point.get('description') or ''}",
                        "来源页码："
                        + ",".join(str(page) for page in pages_value),
                        f"来源摘录：{point.get('source_excerpt') or ''}",
                    ]
                )
            )
    else:
        for page_no, text in pages:
            value = (text or "").strip()
            if not value:
                continue
            allowed_pages.add(page_no)
            parts.append(f"[第 {page_no} 页]\n{value}")
    text = "\n\n".join(parts)
    truncated = False
    if len(text) > limit:
        text = text[:limit] + "\n…[来源已截断]"
        truncated = True
    return text, sorted(allowed_pages), truncated


def generation_messages(
    *,
    source_text: str,
    allowed_pages: list[int],
    knowledge_point_ids: list[str],
    count: int,
    question_types: list[str],
    difficulty: str,
    instructions: str | None,
    truncated: bool,
) -> list[dict[str, str]]:
    system = (
        "你是严谨的课程出题助手。只根据给定的来源材料出题，不得编造来源以外的知识。"
        "只返回一个 JSON 对象，格式为："
        '{"questions":[{"type":"题型","stem":"题干",'
        '"options":[{"key":"A","text":"选项"}]或null,'
        '"answer_json":客观题答案或null,"reference_answer":主观题参考答案或null,'
        '"explanation":"解析","difficulty":"easy/medium/hard","default_score":1.0,'
        '"scoring_rubric":[],"knowledge_point_ids":["id"],"page_numbers":[1],'
        '"source_excerpt":"原文摘录"}]}。不要输出 Markdown 代码块或额外文字。'
        "选择题必须有至少两个选项和合法的 answer_json；判断题 answer_json 必须是布尔值；"
        "填空题 answer_json 是答案数组或 reference_answer；主观题必须提供 reference_answer。"
    )
    user_parts = [
        f"请生成 {count} 道题。允许的题型：{', '.join(question_types)}。"
        f"目标难度：{difficulty}。",
        "只能使用以下知识点 ID："
        + (", ".join(knowledge_point_ids) if knowledge_point_ids else "无（knowledge_point_ids 必须为空数组）"),
        "page_numbers 只能使用以下来源页码："
        + (", ".join(str(page) for page in allowed_pages) if allowed_pages else "无（page_numbers 必须为空数组）"),
    ]
    if truncated:
        user_parts.append("来源材料因长度限制已截断，只能基于可见内容出题。")
    if instructions and instructions.strip():
        user_parts.append("用户补充要求：" + instructions.strip())
    user_parts.append("来源材料：\n" + (source_text or "（无）"))
    return [
        {"role": "system", "content": system},
        {"role": "user", "content": "\n\n".join(user_parts)},
    ]


def parse_json_object(text: str) -> dict:
    value = (text or "").strip().lstrip("\ufeff")
    if value.startswith("```"):
        value = re.sub(r"^```(?:json)?\s*", "", value, flags=re.IGNORECASE)
        value = re.sub(r"\s*```$", "", value)
    try:
        parsed = json.loads(value)
    except (TypeError, ValueError):
        start = value.find("{")
        end = value.rfind("}")
        if start < 0 or end <= start:
            raise ValueError("AI 返回的内容不是有效 JSON 对象")
        try:
            parsed = json.loads(value[start : end + 1])
        except (TypeError, ValueError) as exc:
            raise ValueError("AI 返回的内容不是有效 JSON 对象") from exc
    if not isinstance(parsed, dict):
        raise ValueError("AI 返回的内容不是 JSON 对象")
    return parsed
