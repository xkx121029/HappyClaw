"""Outcome feedback for transferred lessons.

A lesson is only worth transferring if it keeps working. Every finished turn
records whether the lessons that were relevant to it were followed by success
or failure, and ``transfer()`` ranks lessons by that track record: a lesson that
never helped sinks, one that repeatedly helped rises.

A lesson that keeps failing is **retired**: it stops being transferred, so the
system stops repeating advice that does not work. Retired lessons are still
tracked — if similar tasks start succeeding again their reliability recovers and
they come back, so retirement is a demotion, not a deletion.

Storage is one small JSON document — lessons are few (tens), so a read-modify-
write per turn is cheaper than an index and keeps the file human-readable.
"""

from __future__ import annotations

import time
from collections.abc import Callable, Iterable, Sequence
from dataclasses import dataclass
from typing import Any

from happyclaw.infra.cognition.paths import cognition_root
from happyclaw.infra.evolution.storage import JsonStore
from happyclaw.infra.utils.paths import PathLayout

#: Laplace prior: a brand-new lesson starts at 0.5, not 1.0.
_PRIOR_SUCCESS = 1.0
_PRIOR_TOTAL = 2.0
_NEUTRAL = _PRIOR_SUCCESS / _PRIOR_TOTAL

#: A lesson needs this much evidence before it can be retired, so one unlucky
#: turn cannot silence advice that has not been tried enough.
RETIRE_MIN_APPLIED = 3
RETIRE_MAX_RELIABILITY = 0.4


@dataclass(frozen=True)
class LessonStat:
    """How one lesson has performed when it was relevant to a task."""

    lesson: str
    applied: int = 0
    succeeded: int = 0
    failed: int = 0
    last_applied: int = 0

    @property
    def reliability(self) -> float:
        return (self.succeeded + _PRIOR_SUCCESS) / (self.applied + _PRIOR_TOTAL)

    @property
    def retired(self) -> bool:
        """Whether this lesson has failed often enough to stop being used."""
        return self.applied >= RETIRE_MIN_APPLIED and self.reliability < RETIRE_MAX_RELIABILITY

    def to_dict(self) -> dict[str, Any]:
        return {
            "lesson": self.lesson,
            "applied": self.applied,
            "succeeded": self.succeeded,
            "failed": self.failed,
            "reliability": round(self.reliability, 4),
            "last_applied": self.last_applied,
            "retired": self.retired,
        }


class LessonFeedback:
    """Track how often each transferred lesson was followed by success."""

    def __init__(self, paths: PathLayout, *, clock: Callable[[], float] = time.time) -> None:
        self._store = JsonStore(cognition_root(paths) / "feedback")
        self._clock = clock

    def _raw(self) -> dict[str, Any]:
        payload = self._store.read("lessons.json", {})
        return payload if isinstance(payload, dict) else {}

    def stats(self) -> dict[str, LessonStat]:
        out: dict[str, LessonStat] = {}
        for lesson, entry in self._raw().items():
            if not isinstance(entry, dict):
                continue
            out[str(lesson)] = LessonStat(
                lesson=str(lesson),
                applied=int(entry.get("applied") or 0),
                succeeded=int(entry.get("succeeded") or 0),
                failed=int(entry.get("failed") or 0),
                last_applied=int(entry.get("last_applied") or 0),
            )
        return out

    def record(self, lessons: Iterable[str], *, success: bool) -> None:
        """Credit or blame every lesson that was relevant to one finished turn."""
        cleaned = [str(item).strip() for item in lessons if str(item).strip()]
        if not cleaned:
            return
        data = self._raw()
        now = int(self._clock())
        for lesson in dict.fromkeys(cleaned):
            entry = data.get(lesson)
            current = entry if isinstance(entry, dict) else {}
            data[lesson] = {
                "applied": int(current.get("applied") or 0) + 1,
                "succeeded": int(current.get("succeeded") or 0) + (1 if success else 0),
                "failed": int(current.get("failed") or 0) + (0 if success else 1),
                "last_applied": now,
            }
        self._store.write("lessons.json", data)

    def reliability(self, lesson: str) -> float:
        stat = self.stats().get(lesson)
        return stat.reliability if stat is not None else _NEUTRAL

    def retired(self) -> tuple[str, ...]:
        """Lessons that have failed often enough to stop being transferred."""
        return tuple(
            stat.lesson
            for stat in sorted(self.stats().values(), key=lambda item: item.lesson)
            if stat.retired
        )

    def rank(self, lessons: Sequence[str]) -> list[str]:
        """Stable sort by track record, dropping lessons that keep failing."""
        stats = self.stats()
        kept = [
            (index, lesson)
            for index, lesson in enumerate(lessons)
            if not (lesson in stats and stats[lesson].retired)
        ]
        kept.sort(
            key=lambda pair: (
                -(stats[pair[1]].reliability if pair[1] in stats else _NEUTRAL),
                pair[0],
            )
        )
        return [lesson for _, lesson in kept]

    def summary(self, *, limit: int = 10) -> list[dict[str, Any]]:
        stats = sorted(self.stats().values(), key=lambda item: item.applied, reverse=True)
        return [item.to_dict() for item in stats[: max(int(limit), 1)]]


__all__ = [
    "RETIRE_MAX_RELIABILITY",
    "RETIRE_MIN_APPLIED",
    "LessonFeedback",
    "LessonStat",
]
