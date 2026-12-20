"""Cognitive layer API: perceive, remember, learn, reason, benchmark."""

from __future__ import annotations

from typing import Any, Literal

from fastapi import APIRouter, Depends, HTTPException, Query
from pydantic import BaseModel, Field

from happyclaw.api.deps import get_server, require_permission
from happyclaw.infra.cognition.planner import DecisionPlan, StepOutcome
from happyclaw.infra.cognition.plans import StoredPlan
from happyclaw.infra.cognition.reasoning import Rule
from happyclaw.infra.cognition.schema import Percept
from happyclaw.infra.cognition.service import CognitionService
from happyclaw.infra.utils.ulid import new_ulid

router = APIRouter(prefix="/cognition", tags=["cognition"])


class PerceptBody(BaseModel):
    id: str | None = None
    modality: str = "text"
    content: str = Field(min_length=1)
    uri: str = ""
    confidence: float = 1.0
    #: Unix seconds; lets fusion tell a stale reading from a live conflict.
    created_at: int = 0


class RuleBody(BaseModel):
    id: str = Field(min_length=1)
    premises: list[str] = Field(min_length=1)
    conclusion: str = Field(min_length=1)
    confidence: float = 1.0
    explanation: str = ""


class ThinkBody(BaseModel):
    task: str = Field(min_length=1)
    agent_id: str | None = None
    percepts: list[PerceptBody] = Field(default_factory=list)
    facts: list[str] = Field(default_factory=list)
    rules: list[RuleBody] = Field(default_factory=list)
    goal: str | None = None
    use_memory: bool = True
    use_knowledge: bool = True
    #: Also use if-then rules induced from the causal journal, and cite the
    #: failure patterns it learned as a ``risk`` step.
    use_causal: bool = False
    #: Also use conclusions the layer inferred earlier as premises. Off by
    #: default: an inference is not an observation.
    use_derived: bool = False
    #: Also use if-then rules induced from repeated statements in documents.
    use_learned_rules: bool = False
    #: Remember a confident conclusion as a ``derived`` knowledge atom.
    learn: bool = True


class PlanBody(ThinkBody):
    """Same inputs as ``/think``, plus whether the plan should outlive the turn."""

    #: Persist the plan so a later turn can track or repair it by id.
    persist: bool = False
    #: Reuse the procedure of the most similar finished plan.
    use_plans: bool = True
    #: Continue the most similar unfinished plan instead of replanning.
    resume: bool = True


class RevalidateBody(BaseModel):
    """The rule base to replay stored proofs against."""

    rules: list[RuleBody] = Field(default_factory=list)


class RememberBody(BaseModel):
    task: str = Field(min_length=1)
    outcome: str = ""
    lessons: list[str] = Field(default_factory=list)
    tags: list[str] = Field(default_factory=list)
    success: bool = True
    agent_id: str = ""


class RecallBody(BaseModel):
    query: str = Field(min_length=1)
    k: int = Field(5, ge=1, le=50)
    agent_id: str | None = None


class ReinforceBody(BaseModel):
    """Episodes whose transferred lessons were followed by success."""

    episode_ids: list[str] = Field(min_length=1)


class LearnBody(BaseModel):
    documents: list[str] = Field(min_length=1)


class CausalObservationBody(BaseModel):
    cause: str = Field(min_length=1)
    effect: str = Field(min_length=1)
    cause_ts: float | None = None
    effect_ts: float | None = None


class CausalBody(BaseModel):
    observations: list[CausalObservationBody] = Field(default_factory=list)
    cause: str = Field(min_length=1)
    query: Literal["effects", "intervene", "counterfactual", "explain", "risks"] = "effects"
    effect: str | None = None
    min_support: int = Field(2, ge=1, le=100)
    max_depth: int = Field(4, ge=1, le=12)
    #: Use the cause→effect pairs accumulated by finished turns instead of the
    #: caller-supplied list.
    use_journal: bool = False


class PlanTrackBody(BaseModel):
    """A plan returned by ``/plan`` plus what has actually run so far.

    Either pass the plan inline (``task`` + ``steps``) or reference a persisted
    plan by ``plan_id``; the stored plan wins when both are present.
    """

    task: str = ""
    steps: list[dict[str, Any]] = Field(default_factory=list)
    outcomes: list[dict[str, Any]] = Field(default_factory=list)
    plan_id: str = ""


class PlanReplanBody(PlanTrackBody):
    """Same as :class:`PlanTrackBody`, plus lessons to cite in repair steps."""

    lessons: list[str] = Field(default_factory=list)


def _service(server: Any) -> CognitionService:
    return CognitionService(server.paths)


def _percepts(items: list[PerceptBody]) -> list[Percept]:
    percepts: list[Percept] = []
    for item in items:
        payload = item.model_dump()
        payload["id"] = payload.get("id") or new_ulid()
        percept = Percept.from_dict(payload)
        if percept is not None:
            percepts.append(percept)
    return percepts


def _rules(items: list[RuleBody]) -> list[Rule]:
    return [
        Rule.of(
            item.id,
            item.premises,
            item.conclusion,
            item.confidence,
            item.explanation,
        )
        for item in items
    ]


@router.get("/status")
async def cognition_status(
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    return _service(server).status()


@router.get("/capabilities")
async def cognition_capabilities(
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    return {"capabilities": _service(server).registry.snapshot()}


@router.post("/think")
async def cognition_think(
    body: ThinkBody,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    result = _service(server).think(
        body.task,
        percepts=_percepts(body.percepts),
        facts=body.facts,
        rules=_rules(body.rules),
        goal=body.goal,
        use_memory=body.use_memory,
        use_knowledge=body.use_knowledge,
        use_causal=body.use_causal,
        use_derived=body.use_derived,
        use_learned_rules=body.use_learned_rules,
        learn=body.learn,
        agent_id=body.agent_id,
    )
    return result.to_dict()


@router.post("/plan")
async def cognition_plan(
    body: PlanBody,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    service = _service(server)
    plan = service.plan(
        body.task,
        percepts=_percepts(body.percepts),
        facts=body.facts,
        rules=_rules(body.rules),
        goal=body.goal,
        use_memory=body.use_memory,
        use_knowledge=body.use_knowledge,
        use_causal=body.use_causal,
        use_plans=body.use_plans,
        use_derived=body.use_derived,
        use_learned_rules=body.use_learned_rules,
        resume=body.resume,
        agent_id=body.agent_id,
    )
    payload = plan.to_dict()
    if body.persist:
        # A multi-step task spans turns; the id is how the next turn resumes.
        payload["plan_id"] = service.save_plan(plan).id
    return payload


@router.get("/plans")
async def cognition_plans(
    limit: int = Query(20, ge=1, le=100),
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    """Persisted plans, newest first, with the progress each one reached."""
    return {"plans": [item.to_dict() for item in _service(server).list_plans(limit=limit)]}


@router.get("/plans/{plan_id}")
async def cognition_plan_detail(
    plan_id: str,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    stored = _service(server).load_plan(plan_id)
    if stored is None:
        raise HTTPException(status_code=404, detail="plan not found")
    return stored.to_dict()


def _outcomes(body: PlanTrackBody) -> list[StepOutcome]:
    return [
        StepOutcome(
            step_id=str(item.get("step_id") or ""),
            status=str(item.get("status") or "done"),
            note=str(item.get("note") or ""),
        )
        for item in body.outcomes
        if isinstance(item, dict)
    ]


def _plan_and_outcomes(
    body: PlanTrackBody, service: CognitionService
) -> tuple[DecisionPlan, list[StepOutcome], StoredPlan | None]:
    stored = service.load_plan(body.plan_id) if body.plan_id else None
    if body.plan_id and stored is None:
        # Silently tracking an empty plan would report "complete" for a task
        # that never ran; a missing id is a client error.
        raise HTTPException(status_code=404, detail="plan not found")
    plan = (
        stored.plan
        if stored is not None
        else DecisionPlan.from_dict({"task": body.task, "steps": body.steps})
    )
    return plan, _outcomes(body), stored


@router.post("/plan/track")
async def cognition_plan_track(
    body: PlanTrackBody,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    """Report what is done, blocked and next for a plan being executed."""
    service = _service(server)
    plan, outcomes, stored = _plan_and_outcomes(body, service)
    if stored is None:
        return service.track_plan(plan, outcomes).to_dict()
    tracked = service.track_stored(stored.id, outcomes)
    if tracked is None:  # pragma: no cover - the plan was loaded a moment ago
        raise HTTPException(status_code=404, detail="plan not found")
    updated, progress = tracked
    return {
        "plan_id": updated.id,
        "plan": updated.plan.to_dict(),
        "progress": progress.to_dict(),
        "complete": updated.complete,
    }


@router.post("/plan/replan")
async def cognition_plan_replan(
    body: PlanReplanBody,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    """Repair a plan whose steps failed, keeping what already ran."""
    service = _service(server)
    plan, outcomes, stored = _plan_and_outcomes(body, service)
    result = service.replan(plan, outcomes, lessons=body.lessons)
    payload: dict[str, Any] = {
        "progress": service.track_plan(plan, outcomes).to_dict(),
        **result.to_dict(),
    }
    if stored is not None:
        # Keep the same id: the repaired plan is the continuation of this task,
        # and the response already records what was dropped and added.
        repaired = service.save_plan(result.plan, plan_id=stored.id)
        repaired_progress = service.track_plan(result.plan, outcomes)
        service.plans.record(repaired.id, repaired_progress)
        payload["plan_id"] = repaired.id
        payload["repaired_progress"] = repaired_progress.to_dict()
    return payload


@router.post("/remember")
async def cognition_remember(
    body: RememberBody,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    episode = _service(server).remember(
        task=body.task,
        outcome=body.outcome,
        lessons=body.lessons,
        tags=body.tags,
        success=body.success,
        agent_id=body.agent_id,
    )
    return episode.to_dict()


@router.post("/recall")
async def cognition_recall(
    body: RecallBody,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    hits = _service(server).memory.recall(body.query, k=body.k, agent_id=body.agent_id)
    return {"query": body.query, "hits": [hit.to_dict() for hit in hits]}


@router.post("/memory/reinforce")
async def cognition_memory_reinforce(
    body: ReinforceBody,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    """Credit episodes whose lessons were recalled and then worked."""
    episodes = _service(server).reinforce(body.episode_ids)
    return {"reinforced": [episode.to_dict() for episode in episodes]}


@router.post("/learn")
async def cognition_learn(
    body: LearnBody,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    return _service(server).learn(body.documents).to_dict()


@router.post("/consolidate")
async def cognition_consolidate(
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    """Run the buffered induction pass and consolidate memory now."""
    result = _service(server).consolidate()
    return {**result, "pending": _service(server).autolearn_pending()}


@router.get("/knowledge")
async def cognition_knowledge(
    limit: int = Query(50, ge=1, le=200),
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    service = _service(server)
    return {
        "stats": service.ledger.stats(),
        "atoms": [atom.to_dict() for atom in service.knowledge(limit=limit)],
    }


@router.get("/knowledge/conflicts")
async def cognition_knowledge_conflicts(
    limit: int = Query(20, ge=1, le=100),
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    """Active knowledge atoms that assert opposite things."""
    conflicts = _service(server).knowledge_conflicts(limit=limit)
    return {"conflicts": [item.to_dict() for item in conflicts]}


@router.post("/knowledge/resolve")
async def cognition_knowledge_resolve(
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    """Arbitrate every current conflict by evidence (confidence, support, recency)."""
    return {"resolved": _service(server).resolve_conflicts()}


@router.post("/knowledge/revalidate")
async def cognition_knowledge_revalidate(
    body: RevalidateBody,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    """Retire derived atoms whose stored proof no longer holds."""
    return _service(server).revalidate(_rules(body.rules))


@router.get("/knowledge/questions")
async def cognition_knowledge_questions(
    limit: int = Query(20, ge=1, le=100),
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    """Gaps the reasoner recorded, plus the ones knowledge has since closed."""
    service = _service(server)
    return {
        "stats": service.questions.stats(),
        "open": service.open_questions(limit=limit),
        "resolved": service.resolved_questions(limit=limit),
    }


@router.get("/knowledge/rules")
async def cognition_knowledge_rules(
    limit: int = Query(50, ge=1, le=200),
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    """If-then rules induced from documents, with the support behind each."""
    service = _service(server)
    return {
        "stats": service.rule_book.stats(),
        "rules": service.learned_rules(limit=limit),
    }


@router.get("/fusion/trust")
async def cognition_fusion_trust(
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    """Per-modality trust learned from staleness conflicts, with base weights."""
    return _service(server).modality_trust()


@router.post("/causal")
async def cognition_causal(
    body: CausalBody,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    service = _service(server)
    if body.use_journal:
        return service.causal_from_journal(
            cause=body.cause,
            query=body.query,
            effect=body.effect,
            min_support=body.min_support,
            max_depth=body.max_depth,
        )
    return service.causal(
        [item.model_dump() for item in body.observations],
        cause=body.cause,
        query=body.query,
        effect=body.effect,
        min_support=body.min_support,
        max_depth=body.max_depth,
    )


@router.get("/memory")
async def cognition_memory(
    limit: int = Query(50, ge=1, le=200),
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    return {"episodes": _service(server).memory_episodes(limit=limit)}


@router.get("/benchmarks")
async def cognition_benchmarks(
    limit: int = Query(20, ge=1, le=100),
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    return {"reports": _service(server).benchmark_history(limit=limit)}


@router.get("/benchmarks/trend")
async def cognition_benchmark_trend(
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    """Per-dimension drift between the two newest benchmark runs."""
    return {"trend": _service(server).benchmark_trend()}


@router.post("/benchmark")
async def cognition_benchmark(
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    return _service(server).benchmark().to_dict()


__all__ = ["router"]
