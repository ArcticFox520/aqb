"""Pluggable spaced-review scheduling strategies; SM-2 is the default."""
from __future__ import annotations

from dataclasses import dataclass

from app.core.errors import BusinessValidationError


@dataclass(frozen=True)
class ReviewState:
    interval_days: float
    ease_factor: float
    repetitions: int
    lapses: int
    mastery_level: int
    status: str


@dataclass(frozen=True)
class ReviewResult:
    interval_days: float
    ease_factor: float
    repetitions: int
    lapses: int
    mastery_level: int
    status: str
    due_at: int


def quality_for_ratio(config: dict, ratio: float) -> int:
    clamped = max(0.0, min(1.0, float(ratio)))
    for item in sorted(
        config.get("quality_from_ratio") or [],
        key=lambda value: float(value["min_ratio"]),
        reverse=True,
    ):
        if clamped >= float(item["min_ratio"]):
            return int(item["quality"])
    return 0


class SM2Strategy:
    name = "sm2"

    def schedule(
        self,
        state: ReviewState | None,
        *,
        quality: int,
        now: int,
        config: dict,
    ) -> ReviewResult:
        q = max(0, min(5, int(quality)))
        ease = float(
            state.ease_factor if state is not None else config["ease_default"]
        )
        ease = max(
            float(config["min_ease"]),
            ease + 0.1 - (5 - q) * (0.08 + (5 - q) * 0.02),
        )
        repetitions = int(state.repetitions) if state is not None else 0
        lapses = int(state.lapses) if state is not None else 0
        interval = float(state.interval_days) if state is not None else 0.0
        if q < 3:
            repetitions = 0
            lapses += 1
            interval = float(config["initial_interval_days"])
        else:
            repetitions += 1
            if repetitions == 1:
                interval = float(config["initial_interval_days"])
            elif repetitions == 2:
                interval = 6.0
            else:
                interval = max(interval, 0.0) * ease
        if state is not None and state.status == "paused":
            status = "paused"
        elif q < 3:
            status = "active"
        elif interval >= float(config["mastered_interval_days"]):
            status = "mastered"
        else:
            status = "active"
        return ReviewResult(
            interval_days=interval,
            ease_factor=round(ease, 6),
            repetitions=repetitions,
            lapses=lapses,
            mastery_level=q,
            status=status,
            due_at=now + int(round(interval * 86_400_000)),
        )


def get_strategy(name: str):
    if name == "sm2":
        return SM2Strategy()
    raise BusinessValidationError("不支持的复习策略")
