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
