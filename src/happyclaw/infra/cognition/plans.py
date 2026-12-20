"""Durable decision plans.

A multi-step task spans several turns, but a plan built in one turn used to die
with that turn: the next turn had to rebuild it from scratch and could not tell
which steps had already run. The store keeps the plan together with its latest
progress, so tracking resumes from where the previous turn stopped and a
replan repairs the surviving steps instead of restarting the task.

Storage is one JSON document per plan under ``~/.happyclaw/cognition/plans``,
written atomically through :class:`JsonStore`.
"""

from __future__ import annotations

import time
from collections.abc import Callable
from dataclasses import dataclass, replace
from typing import Any

from happyclaw.infra.cognition.paths import cognition_root
from happyclaw.infra.cognition.planner import DecisionPlan, PlanProgress
from happyclaw.infra.cognition.vectors import cosine, hash_embed, jaccard, tokenize
from happyclaw.infra.evolution.storage import JsonStore
from happyclaw.infra.utils.paths import PathLayout
from happyclaw.infra.utils.ulid import new_ulid


@dataclass(frozen=True)
class StoredPlan:
    """A plan plus the last progress reported for it."""

    id: str
    plan: DecisionPlan
    progress: PlanProgress | None = None
    created_at: int = 0
    updated_at: int = 0

    @property
    def complete(self) -> bool:
        return self.progress is not None and self.progress.complete

    def to_dict(self) -> dict[str, Any]:
        return {
            "id": self.id,
            "plan": self.plan.to_dict(),
            "progress": self.progress.to_dict() if self.progress is not None else None,
            "complete": self.complete,
            "created_at": self.created_at,
            "updated_at": self.updated_at,
        }

    @classmethod
    def from_dict(cls, payload: Any) -> StoredPlan | None:
        if not isinstance(payload, dict):
            return None
        plan_id = str(payload.get("id") or "").strip()
        plan_payload = payload.get("plan")
        if not plan_id or not isinstance(plan_payload, dict):
            return None
        progress_payload = payload.get("progress")
        return cls(
            id=plan_id,
            plan=DecisionPlan.from_dict(plan_payload),
            progress=(
                PlanProgress.from_dict(progress_payload)
                if isinstance(progress_payload, dict)
                else None
            ),
            created_at=int(payload.get("created_at") or 0),
            updated_at=int(payload.get("updated_at") or 0),
        )


#: A task this similar to an unfinished plan continues it instead of replanning.
DEFAULT_RESUME_SCORE = 0.6


def continuation(stored: StoredPlan, score: float) -> DecisionPlan:
    """The remaining steps of an open plan, ready to be executed.

    Dependencies on finished steps are dropped: they are satisfied, and keeping
    them would make the continuation look blocked. The returned plan carries the
    original id in ``resumed_from`` so saving it updates the same plan instead
    of forking a second copy of the same work.
    """
    done = set(stored.progress.done) if stored.progress is not None else set()
    steps = tuple(
        replace(
            step,
            depends_on=tuple(dep for dep in step.depends_on if dep not in done),
        )
        for step in stored.plan.steps
        if step.id not in done
    )
    return replace(
        stored.plan,
        steps=steps,
        warnings=(
            *stored.plan.warnings,
            f"续接未完成计划（已完成 {len(done)} 步，剩余 {len(steps)} 步）",
        ),
        resumed_from=stored.id,
        done=tuple(sorted(done)),
    )


class PlanStore:
    """JSON-backed store for plans that outlive the turn that built them."""

    def __init__(
        self,
        paths: PathLayout,
        *,
        clock: Callable[[], float] = time.time,
    ) -> None:
        self._store = JsonStore(cognition_root(paths) / "plans")
        self._clock = clock

    def save(self, plan: DecisionPlan, *, plan_id: str | None = None) -> StoredPlan:
        """Persist *plan*, keeping the progress already recorded for its id."""
        cleaned = (plan_id or "").strip()
        existing = self.load(cleaned) if cleaned else None
        now = int(self._clock())
        stored = StoredPlan(
            id=cleaned or new_ulid(),
            plan=plan,
            progress=existing.progress if existing is not None else None,
            created_at=existing.created_at if existing is not None else now,
            updated_at=now,
        )
        self._store.write(f"{stored.id}.json", stored.to_dict())
        return stored

    def load(self, plan_id: str) -> StoredPlan | None:
        cleaned = (plan_id or "").strip()
        if not cleaned:
            return None
        return StoredPlan.from_dict(self._store.read(f"{cleaned}.json"))

    def record(self, plan_id: str, progress: PlanProgress) -> StoredPlan | None:
        """Attach the latest progress to a stored plan."""
        stored = self.load(plan_id)
        if stored is None:
            return None
        updated = replace(stored, progress=progress, updated_at=int(self._clock()))
        self._store.write(f"{updated.id}.json", updated.to_dict())
        return updated

    def recent(self, *, limit: int = 20) -> list[StoredPlan]:
        """Stored plans, most recently updated first."""
        plans = [
            item
            for item in (StoredPlan.from_dict(payload) for payload in self._store.list_documents("."))
            if item is not None
        ]
        plans.sort(key=lambda item: item.updated_at, reverse=True)
        return plans[: max(int(limit), 1)]

    def similar(
        self,
        task: str,
        *,
        min_score: float = 0.6,
        limit: int = 1,
    ) -> list[tuple[StoredPlan, float]]:
        """Finished plans whose task text resembles *task*, best first.

        Only completed plans are candidates: a procedure is worth reusing when
        it actually ran to the end, not when it stalled halfway. The threshold
        is deliberately high — reusing the wrong procedure is worse than
        planning from scratch.
        """
        cleaned = (task or "").strip()
        if not cleaned:
            return []
        query_vector = hash_embed(cleaned)
        query_tokens = tokenize(cleaned)
        scored: list[tuple[StoredPlan, float]] = []
        for stored in self.recent(limit=200):
            if not stored.complete:
                continue
            score = 0.7 * cosine(query_vector, hash_embed(stored.plan.task)) + 0.3 * jaccard(
                query_tokens, tokenize(stored.plan.task)
            )
            if score >= min_score:
                scored.append((stored, score))
        scored.sort(key=lambda item: item[1], reverse=True)
        return scored[: max(int(limit), 1)]

    def open_for(
        self,
        task: str,
        *,
        min_score: float = DEFAULT_RESUME_SCORE,
        limit: int = 1,
    ) -> list[tuple[StoredPlan, float]]:
        """Unfinished plans whose task resembles *task*, best first.

        The mirror image of :meth:`similar`: a finished plan is a procedure to
        reuse, an unfinished one is work to continue. A plan with failed or
        blocked steps is excluded — it needs repair, not blind continuation.
        """
        cleaned = (task or "").strip()
        if not cleaned:
            return []
        query_vector = hash_embed(cleaned)
        query_tokens = tokenize(cleaned)
        scored: list[tuple[StoredPlan, float]] = []
        for stored in self.recent(limit=200):
            if stored.complete:
                continue
            progress = stored.progress
            if progress is not None and (progress.failed or progress.blocked):
                continue
            score = 0.7 * cosine(query_vector, hash_embed(stored.plan.task)) + 0.3 * jaccard(
                query_tokens, tokenize(stored.plan.task)
            )
            if score >= min_score:
                scored.append((stored, score))
        scored.sort(key=lambda item: item[1], reverse=True)
        return scored[: max(int(limit), 1)]
