"""Prompt helpers for AI text and image grading."""
from __future__ import annotations

import json
from typing import Any


def build_grading_messages(
    snapshot: dict[str, Any],
    *,
    answer_text: str | None,
    image_data_urls: list[str],
    max_score: float | None = None,
) -> list[dict[str, Any]]:
    effective_max = float(
        max_score if max_score is not None else snapshot.get("default_score", 1) or 1
    )
    prompt = (
        "你是严谨的阅卷助手。请根据题目、参考答案、评分标准和用户作答评分。"
        "不要编造未提供的题目或答案。只返回一个 JSON 对象，字段为："
        '{"raw_score": 数字, "max_score": 数字, '
        '"scoring_points": [{"point": "评分点", "score": 数字, "reason": "理由"}], '
        '"reason": "得分理由", "loss_reason": "失分原因", '
        '"reference_answer": "参考答案", "suggestions": "改进建议", '
        '"confidence": 0到1之间的数字}。'
        f"题目满分是 {effective_max} 分，raw_score 必须在 0 到满分之间。"
    )
    question = {
        "type": snapshot.get("type"),
        "stem": snapshot.get("stem"),
        "options": snapshot.get("options"),
        "reference_answer": snapshot.get("reference_answer"),
        "answer_json": snapshot.get("answer_json"),
        "explanation": snapshot.get("explanation"),
        "scoring_rubric": snapshot.get("scoring_rubric"),
    }
    text = (
        f"{prompt}\n\n题目与标准答案：\n{json.dumps(question, ensure_ascii=False, indent=2)}"
        f"\n\n用户已确认文本答案：{answer_text or '（无）'}"
    )
    if image_data_urls:
        content: list[dict[str, Any]] = [{"type": "text", "text": text}]
        content.extend(
            {"type": "image_url", "image_url": {"url": url}}
            for url in image_data_urls
        )
        return [{"role": "user", "content": content}]
    return [{"role": "user", "content": text}]
