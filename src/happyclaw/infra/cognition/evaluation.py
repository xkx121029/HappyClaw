"""Standardised benchmarks for the cognitive layer.

Three dimensions are measured, matching the goals of the layer itself:

* **reasoning accuracy** — does explicit inference reach the right conclusion,
  and does the chain cite the expected rules? Cross-modal cases derive their
  premises through :class:`MultimodalFuser`, so the multimodal path is measured
  too, not just the rule engine.
* **generalisation** — can lessons from finished tasks be transferred to a new,
  differently worded task in the same family?
* **self-improvement efficiency** — how many unlabeled document batches are
  needed before the induced knowledge contains the probe statement?
"""

from __future__ import annotations

import tempfile
import time
from collections.abc import Callable, Iterable, Sequence
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from happyclaw.infra.cognition.calibration import MAX_BIAS, CalibrationJournal
from happyclaw.infra.cognition.fusion import MultimodalFuser
from happyclaw.infra.cognition.knowledge import (
    KnowledgeAtom,
    KnowledgeInductor,
    KnowledgeLedger,
)
from happyclaw.infra.cognition.memory import CognitiveMemory
from happyclaw.infra.cognition.paths import cognition_root
from happyclaw.infra.cognition.planner import (
    DecisionPlan,
    DecisionStep,
    PlanProgress,
    StepOutcome,
)
from happyclaw.infra.cognition.plans import PlanStore, continuation
from happyclaw.infra.cognition.promotion import promote_lessons
from happyclaw.infra.cognition.reasoning import CausalModel, Fact, ReasoningEngine, Rule
from happyclaw.infra.cognition.schema import Modality, Percept
from happyclaw.infra.cognition.vectors import jaccard, tokenize
from happyclaw.infra.evolution.storage import JsonStore
from happyclaw.infra.utils.paths import PathLayout
from happyclaw.infra.utils.ulid import new_ulid

WEIGHTS = {"reasoning": 0.4, "generalization": 0.3, "improvement": 0.3}
#: A dimension dropping more than this between two runs counts as a regression.
REGRESSION_THRESHOLD = 0.05


@dataclass(frozen=True)
class ReasoningCase:
    id: str
    facts: tuple[str, ...]
    rules: tuple[tuple[str, tuple[str, ...], str, float], ...]
    goal: str
    expected: bool
    expected_rules: tuple[str, ...] = ()
    fact_confidence: tuple[float, ...] = ()
    #: ``(modality, content)`` pairs fused into extra premises before reasoning;
    #: an optional third element is the observation time in unix seconds.
    percepts: tuple[tuple[str, ...], ...] = ()
    #: Premises the engine must name as missing when the goal is not derivable.
    expected_gaps: tuple[str, ...] = ()
    #: Contradictory fact pairs the engine must report, not silently resolve.
    expected_contradictions: tuple[tuple[str, str], ...] = ()
    #: Premises the conclusion cannot survive without; ``None`` skips the check.
    expected_necessary: tuple[str, ...] | None = None
    #: Premises the chain used but does not depend on; ``None`` skips the check.
    expected_redundant: tuple[str, ...] | None = None


@dataclass(frozen=True)
class GeneralizationCase:
    id: str
    family: str
    train: tuple[tuple[str, str, tuple[str, ...]], ...]
    probe: str
    expected_lessons: tuple[str, ...]


@dataclass(frozen=True)
class CausalCase:
    """A counterfactual question the causal model must answer correctly."""

    id: str
    #: ``(cause, effect)`` pairs observed repeatedly.
    observations: tuple[tuple[str, str], ...]
    cause: str
    effect: str
    expected_reachable: bool
    #: ``None`` skips the necessity check (reachability only).
    expected_necessary: bool | None = None


@dataclass(frozen=True)
class ProcedureCase:
    """A finished plan whose procedure must be found for a similar task."""

    id: str
    family: str
    train_task: str
    train_steps: tuple[str, ...]
    probe: str


@dataclass(frozen=True)
class PromotionCase:
    """A lesson that must become retrievable knowledge after enough successes."""

    id: str
    #: Successful turns: ``(task, outcome, lessons)``.
    turns: tuple[tuple[str, str, tuple[str, ...]], ...]
    probe: str
    #: Substring the promoted atom's statement must contain.
    expected: str


@dataclass(frozen=True)
class ImprovementCase:
    id: str
    batches: tuple[tuple[str, ...], ...]
    probe: str


@dataclass(frozen=True)
class ConflictCase:
    """Contradictory atoms that must be detected and arbitrated."""

    id: str
    #: ``(statement, confidence, support)`` per atom.
    atoms: tuple[tuple[str, float, int], ...]
    expected_conflicts: int
    #: Statement the evidence should keep; empty = no arbitration check.
    expected_winner: str = ""


@dataclass(frozen=True)
class ProofCase:
    """A derived conclusion whose proof is replayed against changed rules."""

    id: str
    facts: tuple[str, ...]
    #: ``(rule_id, premises, conclusion, confidence)`` used to derive.
    rules: tuple[tuple[str, tuple[str, ...], str, float], ...]
    goal: str
    #: Rules used for the replay; ``None`` means the same rules.
    check_rules: tuple[tuple[str, tuple[str, ...], str, float], ...] | None = None
    expected_holds: bool = True
    expected_retired: bool = False


@dataclass(frozen=True)
class QuestionCase:
    """A gap the layer asked about, and whether later knowledge closes it."""

    id: str
    facts: tuple[str, ...]
    #: ``(rule_id, premises, conclusion, confidence)`` used for the first turn.
    rules: tuple[tuple[str, tuple[str, ...], str, float], ...]
    goal: str
    #: Documents the next learning batch induces from; empty = nothing is learned.
    documents: tuple[str, ...] = ()
    #: Questions the first turn must record (its gaps are not thrown away).
    expected_asked: int = 1
    #: Questions still open after the learning batch.
    expected_open: int = 1
    #: Questions the batch must have closed.
    expected_resolved: int = 0
    #: Whether a closed question must also reproduce its goal; ignored when
    #: nothing is expected to close.
    expected_reproduced: bool = True
    #: Whether the reproduced conclusion must be stored as a derived atom.
    expected_derived: bool = False


@dataclass(frozen=True)
class RuleCase:
    """Documents that state a rule, and whether the layer can then use it."""

    id: str
    documents: tuple[str, ...]
    #: ``(premises, conclusion)`` rules that must be usable after the batch.
    expected_rules: tuple[tuple[tuple[str, ...], str], ...] = ()
    #: Facts and goal for a follow-up turn; an empty goal skips that check.
    facts: tuple[str, ...] = ()
    goal: str = ""
    expected_complete: bool | None = None
    #: Whether the follow-up turn opts into induced rules.
    use_learned: bool = True


@dataclass(frozen=True)
class RejectionCase:
    """A statement that lost an arbitration and comes back."""

    id: str
    #: ``(statement, confidence, support)`` for the initial pair.
    atoms: tuple[tuple[str, float, int], ...]
    #: Statement re-asserted after the arbitration.
    reassert: str
    reassert_confidence: float
    reassert_support: int
    expected_confidence: float


@dataclass(frozen=True)
class DerivationCase:
    """A conclusion that must be remembered and then reused as a premise."""

    id: str
    facts: tuple[str, ...]
    #: ``(rule_id, premises, conclusion, confidence)`` for both turns.
    rules: tuple[tuple[str, tuple[str, ...], str, float], ...]
    #: Goal of the first turn; its conclusion is what gets remembered.
    seed_goal: str
    #: Task text of the second turn; it must retrieve the remembered atom.
    probe: str
    #: Goal of the second turn, derived from the remembered conclusion.
    goal: str
    use_derived: bool
    expected_stored: bool = True
    expected_complete: bool = False
    expected_derived: tuple[str, ...] = ()


@dataclass(frozen=True)
class ResumeCase:
    """An unfinished plan that must be continued, not rebuilt."""

    id: str
    task: str
    steps: tuple[str, ...]
    done: tuple[str, ...]
    probe: str
    #: Remaining step ids the continuation must contain; empty = no resumption.
    expected_remaining: tuple[str, ...] = ()


@dataclass(frozen=True)
class SchemaCase:
    """Episodes that must be folded into one schema and reused for a probe."""

    id: str
    #: ``(task, outcome, lessons, success)`` per episode.
    episodes: tuple[tuple[str, str, tuple[str, ...], bool], ...]
    probe: str
    expected_samples: int
    expected_success_rate: float
    expected_lessons: tuple[str, ...] = ()


@dataclass(frozen=True)
class CalibrationCase:
    """A stream of stated confidences whose honesty must be measured."""

    id: str
    #: ``(stated confidence, outcome)`` pairs, in order.
    turns: tuple[tuple[float, bool], ...]
    #: Expected shrink factor; ``None`` skips the check.
    expected_factor: float | None = None
    #: ``over`` / ``under`` / ``calibrated`` — the sign the bias must have.
    expected_bias: str = "calibrated"
    #: Upper bound on the Brier score.
    max_brier: float | None = None


@dataclass(frozen=True)
class DimensionScore:
    dimension: str
    score: float
    passed: int
    total: int
    details: tuple[dict[str, Any], ...] = ()

    def to_dict(self) -> dict[str, Any]:
        return {
            "dimension": self.dimension,
            "score": round(self.score, 4),
            "passed": self.passed,
            "total": self.total,
            "details": list(self.details),
        }

    @classmethod
    def from_dict(cls, payload: Any) -> DimensionScore:
        data = payload if isinstance(payload, dict) else {}
        try:
            score = float(data.get("score", 0.0))
        except (TypeError, ValueError):
            score = 0.0
        return cls(
            dimension=str(data.get("dimension") or ""),
            score=max(0.0, min(1.0, score)),
            passed=int(data.get("passed") or 0),
            total=int(data.get("total") or 0),
            details=tuple(
                item for item in data.get("details") or [] if isinstance(item, dict)
            ),
        )


@dataclass(frozen=True)
class DimensionDelta:
    """How one dimension moved between two benchmark runs."""

    dimension: str
    previous: float
    current: float
    delta: float
    regressed: bool

    def to_dict(self) -> dict[str, Any]:
        return {
            "dimension": self.dimension,
            "previous": round(self.previous, 4),
            "current": round(self.current, 4),
            "delta": round(self.delta, 4),
            "regressed": self.regressed,
        }


@dataclass(frozen=True)
class BenchmarkTrend:
    """Comparison of the newest report against the one before it."""

    previous_at: int
    current_at: int
    overall_delta: float
    dimensions: tuple[DimensionDelta, ...] = ()
    regressions: tuple[str, ...] = ()

    @property
    def regressed(self) -> bool:
        return bool(self.regressions)

    def to_dict(self) -> dict[str, Any]:
        return {
            "previous_at": self.previous_at,
            "current_at": self.current_at,
            "overall_delta": round(self.overall_delta, 4),
            "dimensions": [item.to_dict() for item in self.dimensions],
            "regressions": list(self.regressions),
            "regressed": self.regressed,
        }


@dataclass(frozen=True)
class BenchmarkReport:
    reasoning: DimensionScore
    generalization: DimensionScore
    improvement: DimensionScore
    overall: float
    created_at: int = field(default_factory=lambda: int(time.time()))

    def to_dict(self) -> dict[str, Any]:
        return {
            "overall": round(self.overall, 4),
            "reasoning": self.reasoning.to_dict(),
            "generalization": self.generalization.to_dict(),
            "improvement": self.improvement.to_dict(),
            "created_at": self.created_at,
        }

    @classmethod
    def from_dict(cls, payload: Any) -> BenchmarkReport:
        data = payload if isinstance(payload, dict) else {}
        try:
            overall = float(data.get("overall", 0.0))
        except (TypeError, ValueError):
            overall = 0.0
        return cls(
            reasoning=DimensionScore.from_dict(data.get("reasoning")),
            generalization=DimensionScore.from_dict(data.get("generalization")),
            improvement=DimensionScore.from_dict(data.get("improvement")),
            overall=max(0.0, min(1.0, overall)),
            created_at=int(data.get("created_at") or 0),
        )

    def compare(self, previous: BenchmarkReport) -> BenchmarkTrend:
        """Per-dimension drift against an earlier run.

        A drop larger than :data:`REGRESSION_THRESHOLD` is a regression: the
        benchmark is a gate, not just a number, so a worse run must be visible.
        """
        deltas: list[DimensionDelta] = []
        regressions: list[str] = []
        for current_score, previous_score in (
            (self.reasoning, previous.reasoning),
            (self.generalization, previous.generalization),
            (self.improvement, previous.improvement),
        ):
            delta = current_score.score - previous_score.score
            regressed = delta < -REGRESSION_THRESHOLD
            if regressed:
                regressions.append(current_score.dimension)
            deltas.append(
                DimensionDelta(
                    dimension=current_score.dimension,
                    previous=previous_score.score,
                    current=current_score.score,
                    delta=delta,
                    regressed=regressed,
                )
            )
        return BenchmarkTrend(
            previous_at=previous.created_at,
            current_at=self.created_at,
            overall_delta=self.overall - previous.overall,
            dimensions=tuple(deltas),
            regressions=tuple(regressions),
        )


def _derived_premises(case: ReasoningCase) -> tuple[str, ...]:
    """Premises the multimodal fuser derives for a cross-modal case."""
    if not case.percepts:
        return ()
    percepts: list[Percept] = []
    for index, spec in enumerate(case.percepts, start=1):
        modality, content = spec[0], spec[1]
        created_at = int(spec[2]) if len(spec) > 2 else 0
        percepts.append(
            Percept(
                id=f"{case.id}-p{index}",
                modality=Modality(modality),
                content=content,
                created_at=created_at,
            )
        )
    return MultimodalFuser().fuse(percepts).facts


@dataclass(frozen=True)
class FusionCase:
    """Stale conflicts that should teach the fuser which modality arrives late."""

    id: str
    #: One round of ``(modality, content, created_at)`` percepts per entry.
    rounds: tuple[tuple[tuple[str, str, int], ...], ...]
    #: Modality whose trust must drop below 1.0 afterwards.
    expected_penalised: str = ""
    #: Modality whose trust must stay untouched at 1.0.
    expected_untouched: str = ""
    #: Whether the penalised factor must have reached the floor.
    expected_floor: bool = False
    #: Exact multiplier the penalised modality must end at, when given.
    expected_factor: float | None = None


def evaluate_fusion(cases: Iterable[FusionCase]) -> DimensionScore:
    """Multimodal learning: does a stale loser lose trust, and only it?

    A stale conflict is evidence about the modality that arrived late, not just
    about this reading. The case fuses percepts round by round and checks that
    the loser's factor drops, the winner's stays untouched, and repeated losses
    stop at the floor instead of silencing the modality. Fresh wins restore a
    little trust, so a modality that stops arriving late can climb back.
    """
    from happyclaw.infra.cognition.service import CognitionService
    from happyclaw.infra.cognition.trust import MIN_TRUST

    items = list(cases)
    if not items:
        return DimensionScore("fusion", 0.0, 0, 0)
    passed = 0
    details: list[dict[str, Any]] = []
    for case in items:
        with tempfile.TemporaryDirectory(prefix="happyclaw-fusion-") as tmp:
            service = CognitionService(PathLayout(root=Path(tmp)))
            for round_index, round_percepts in enumerate(case.rounds):
                service.ingest(
                    [
                        Percept(
                            id=f"{case.id}-r{round_index}-p{index}",
                            modality=Modality(modality),
                            content=content,
                            created_at=created_at,
                        )
                        for index, (modality, content, created_at) in enumerate(
                            round_percepts
                        )
                    ]
                )
            values = service.trust.values()
            penalised = values.get(case.expected_penalised, 1.0)
            untouched = values.get(case.expected_untouched, 1.0)
            ok = True
            if case.expected_penalised:
                ok = ok and penalised < 1.0
            if case.expected_untouched:
                ok = ok and untouched == 1.0
            if case.expected_floor:
                ok = ok and penalised == MIN_TRUST
            if case.expected_factor is not None:
                ok = ok and round(penalised, 4) == case.expected_factor
        passed += 1 if ok else 0
        details.append({"id": case.id, "ok": ok, "factors": values})
    return DimensionScore("fusion", passed / len(items), passed, len(items), tuple(details))


def evaluate_reasoning(cases: Iterable[ReasoningCase]) -> DimensionScore:
    items = list(cases)
    if not items:
        return DimensionScore("reasoning", 0.0, 0, 0)
    passed = 0
    details: list[dict[str, Any]] = []
    for case in items:
        confidences = case.fact_confidence or tuple(1.0 for _ in case.facts)
        facts = [
            Fact.of(statement, confidence=confidence)
            for statement, confidence in zip(case.facts, confidences, strict=True)
        ]
        # Cross-modal premises carry the fuser's confidence, not the caller's.
        facts.extend(Fact.of(statement) for statement in _derived_premises(case))
        rules = [Rule.of(*rule) for rule in case.rules]
        engine = ReasoningEngine(facts, rules)
        chain = engine.query(case.goal)
        ok = chain.complete == case.expected
        if ok and case.expected and case.expected_rules:
            fired = {step.rule_id for step in chain.steps}
            ok = set(case.expected_rules) <= fired
        missing: list[str] = []
        if ok and case.expected_gaps:
            # Abduction is measured too: a failed proof must name what it needs.
            missing = sorted({item for gap in engine.gaps(case.goal) for item in gap.missing})
            ok = set(case.expected_gaps) <= set(missing)
        contradictions: list[list[str]] = [list(pair) for pair in chain.contradictions]
        if ok and case.expected_contradictions:
            # Inconsistency must be surfaced, not silently resolved.
            found = {tuple(sorted(pair)) for pair in chain.contradictions}
            ok = {tuple(sorted(pair)) for pair in case.expected_contradictions} <= found
        necessary: list[str] = []
        redundant: list[str] = []
        if ok and (case.expected_necessary is not None or case.expected_redundant is not None):
            # A chain lists what it touched; the justification must separate
            # what the conclusion depends on from what merely happened to hold.
            justification = engine.justification(case.goal)
            necessary = list(justification.necessary)
            redundant = list(justification.redundant)
            if case.expected_necessary is not None:
                ok = set(case.expected_necessary) == set(necessary)
            if ok and case.expected_redundant is not None:
                ok = set(case.expected_redundant) == set(redundant)
        passed += 1 if ok else 0
        details.append(
            {
                "id": case.id,
                "ok": ok,
                "complete": chain.complete,
                "confidence": round(chain.confidence, 4),
                "steps": [step.rule_id for step in chain.steps],
                "missing": missing,
                "contradictions": contradictions,
                "necessary": necessary,
                "redundant": redundant,
            }
        )
    return DimensionScore("reasoning", passed / len(items), passed, len(items), tuple(details))


def evaluate_causal(cases: Iterable[CausalCase]) -> DimensionScore:
    """Counterfactual accuracy: reachability and necessity, not just edges."""
    items = list(cases)
    if not items:
        return DimensionScore("causal", 0.0, 0, 0)
    passed = 0
    details: list[dict[str, Any]] = []
    for case in items:
        model = CausalModel(min_support=2)
        for cause, effect in case.observations:
            model.observe(cause, effect, cause_ts=1, effect_ts=2)
        detail = model.counterfactual_detail(case.cause, case.effect)
        ok = detail.reachable == case.expected_reachable
        if ok and case.expected_necessary is not None:
            ok = detail.necessary == case.expected_necessary
        passed += 1 if ok else 0
        details.append(
            {
                "id": case.id,
                "ok": ok,
                "reachable": detail.reachable,
                "necessary": detail.necessary,
                "strength_without": round(detail.strength_without, 4),
                "explanation": detail.explain(),
            }
        )
    return DimensionScore("causal", passed / len(items), passed, len(items), tuple(details))


def evaluate_generalization(
    cases: Iterable[GeneralizationCase],
    *,
    memory_factory: Callable[[], CognitiveMemory],
) -> DimensionScore:
    items = list(cases)
    if not items:
        return DimensionScore("generalization", 0.0, 0, 0)
    score = 0.0
    passed = 0
    details: list[dict[str, Any]] = []
    for case in items:
        memory = memory_factory()
        for task, outcome, lessons in case.train:
            memory.remember(task=task, outcome=outcome, lessons=lessons)
        plan = memory.transfer(case.probe)
        expected = list(case.expected_lessons)
        found = [lesson for lesson in expected if lesson in plan.lessons]
        ratio = len(found) / len(expected) if expected else 0.0
        score += ratio
        if ratio >= 1.0:
            passed += 1
        details.append(
            {
                "id": case.id,
                "family": case.family,
                "ratio": round(ratio, 4),
                "confidence": round(plan.confidence, 4),
                "found": found,
                "missing": [lesson for lesson in expected if lesson not in found],
            }
        )
    return DimensionScore("generalization", score / len(items), passed, len(items), tuple(details))


def evaluate_procedure(
    cases: Iterable[ProcedureCase],
    *,
    plan_factory: Callable[[], PlanStore],
) -> DimensionScore:
    """Procedure transfer: does a finished plan get found for a similar task?"""
    items = list(cases)
    if not items:
        return DimensionScore("procedure", 0.0, 0, 0)
    passed = 0
    details: list[dict[str, Any]] = []
    for case in items:
        store = plan_factory()
        steps = tuple(
            DecisionStep(id=f"s{index}", action=action, rationale="")
            for index, action in enumerate(case.train_steps, start=1)
        ) + (DecisionStep(id="execute", action="执行任务", rationale=""),)
        stored = store.save(DecisionPlan(task=case.train_task, steps=steps))
        # Only a plan that ran to the end is a reusable procedure.
        store.record(
            stored.id,
            PlanProgress(task=case.train_task, done=tuple(step.id for step in steps)),
        )
        matches = store.similar(case.probe)
        ok = bool(matches) and matches[0][0].id == stored.id
        passed += 1 if ok else 0
        details.append(
            {
                "id": case.id,
                "family": case.family,
                "ok": ok,
                "score": round(matches[0][1], 4) if matches else 0.0,
            }
        )
    return DimensionScore("procedure", passed / len(items), passed, len(items), tuple(details))


def evaluate_conflict(cases: Iterable[ConflictCase]) -> DimensionScore:
    """Knowledge hygiene: are contradictions detected and arbitrated?

    A ledger that keeps both "需要 扩容" and "不需要 扩容" makes every later
    retrieval cite a contradiction. The case asserts the pair is found, the
    evidence picks the right survivor, and the loser is deprecated rather than
    silently dropped.

    Each case runs in its own scratch ledger: atoms merge by statement, so a
    shared store would let one case's evidence decide the next case's winner.
    """
    items = list(cases)
    if not items:
        return DimensionScore("conflict", 0.0, 0, 0)
    passed = 0
    details: list[dict[str, Any]] = []
    for case in items:
        with tempfile.TemporaryDirectory(prefix="happyclaw-conflict-") as tmp:
            ledger = KnowledgeLedger(PathLayout(root=Path(tmp)))
            ledger.assert_atoms(
                [
                    KnowledgeAtom(
                        id=new_ulid(),
                        statement=statement,
                        kind="derived",
                        support=support,
                        confidence=confidence,
                    )
                    for statement, confidence, support in case.atoms
                ]
            )
            conflicts = ledger.conflicts()
            ok = len(conflicts) == case.expected_conflicts
            winner = ""
            if ok and case.expected_winner:
                winner = conflicts[0].winner.statement
                ok = winner == case.expected_winner
                if ok:
                    ledger.resolve(conflicts[0])
                    active = {
                        atom.statement
                        for atom in ledger.list_atoms(active_only=True, limit=200)
                    }
                    ok = winner in active and conflicts[0].loser.statement not in active
        passed += 1 if ok else 0
        details.append(
            {
                "id": case.id,
                "ok": ok,
                "conflicts": len(conflicts),
                "winner": winner,
            }
        )
    return DimensionScore(
        "conflict", passed / len(items), passed, len(items), tuple(details)
    )


def evaluate_proof(cases: Iterable[ProofCase]) -> DimensionScore:
    """Knowledge provenance: can a stored conclusion be re-checked?

    A conclusion is only as good as the rules that produced it. The case derives
    a conclusion, replays its stored chain against the current rules, and — when
    the chain no longer holds — checks that revalidation retires the atom.
    """
    from happyclaw.infra.cognition.service import CognitionService

    items = list(cases)
    if not items:
        return DimensionScore("proof", 0.0, 0, 0)
    passed = 0
    details: list[dict[str, Any]] = []
    for case in items:
        with tempfile.TemporaryDirectory(prefix="happyclaw-proof-") as tmp:
            service = CognitionService(PathLayout(root=Path(tmp)))
            rules = tuple(
                Rule.of(rule_id, premises, conclusion, confidence)
                for rule_id, premises, conclusion, confidence in case.rules
            )
            result = service.think("推导", facts=case.facts, rules=rules, goal=case.goal)
            atom_id = result.derived or ""
            check = tuple(
                Rule.of(rule_id, premises, conclusion, confidence)
                for rule_id, premises, conclusion, confidence in (
                    case.rules if case.check_rules is None else case.check_rules
                )
            )
            verdict = service.verify_derived(atom_id, check)
            ok = bool(atom_id) and verdict.holds == case.expected_holds
            retired = False
            if ok and case.expected_retired:
                report = service.revalidate(check)
                retired = any(item["id"] == atom_id for item in report["retired"])
                ok = retired
        passed += 1 if ok else 0
        details.append(
            {
                "id": case.id,
                "ok": ok,
                "holds": verdict.holds,
                "retired": retired,
            }
        )
    return DimensionScore(
        "proof", passed / len(items), passed, len(items), tuple(details)
    )


def evaluate_questions(cases: Iterable[QuestionCase]) -> DimensionScore:
    """Knowledge iteration: is a recorded gap noticed when it finally closes?

    Reporting missing premises is only useful if the layer remembers them. The
    case asks a goal that cannot be derived, checks the gap became an open
    question, then feeds a batch of unlabeled documents and checks whether the
    questions the new knowledge covers are resolved — and an unrelated batch
    leaves them open.
    """
    from happyclaw.infra.cognition.service import CognitionService

    items = list(cases)
    if not items:
        return DimensionScore("questions", 0.0, 0, 0)
    passed = 0
    details: list[dict[str, Any]] = []
    for case in items:
        with tempfile.TemporaryDirectory(prefix="happyclaw-questions-") as tmp:
            service = CognitionService(PathLayout(root=Path(tmp)))
            rules = tuple(
                Rule.of(rule_id, premises, conclusion, confidence)
                for rule_id, premises, conclusion, confidence in case.rules
            )
            result = service.think("推导", facts=case.facts, rules=rules, goal=case.goal)
            if case.documents:
                service.learn(case.documents)
            opened = service.questions.open()
            resolved = service.questions.resolved()
            ok = (
                len(result.questions) == case.expected_asked
                and len(opened) == case.expected_open
                and len(resolved) == case.expected_resolved
            )
            if ok and case.expected_resolved:
                ok = resolved[0].reproduced == case.expected_reproduced
            derived = False
            if ok and case.expected_derived:
                # A reproduced conclusion must land in the ledger with its proof,
                # not just be reported once and forgotten.
                match = next(
                    (
                        atom
                        for atom in service.knowledge(limit=200)
                        if atom.kind == "derived" and atom.statement == case.goal
                    ),
                    None,
                )
                derived = match is not None and service.ledger.proof(match.id) is not None
                ok = derived
        passed += 1 if ok else 0
        details.append(
            {
                "id": case.id,
                "ok": ok,
                "asked": len(result.questions),
                "open": len(opened),
                "resolved": len(resolved),
                "reproduced": bool(resolved and resolved[0].reproduced),
                "derived": derived,
            }
        )
    return DimensionScore(
        "questions", passed / len(items), passed, len(items), tuple(details)
    )


def evaluate_rule_learning(cases: Iterable[RuleCase]) -> DimensionScore:
    """Knowledge iteration: are rules stated in text learned, not just patterns?

    Documents that repeat 「如果 X 那么 Y」 state a rule; a single mention is an
    anecdote. The case learns a batch, checks which rules became usable, and —
    when a goal is given — whether the reasoner can chain the induced rule.
    Opting out must leave the rule unused: an induced rule is weaker evidence
    than a rule the caller stated, so it is never applied silently.
    """
    from happyclaw.infra.cognition.service import CognitionService

    items = list(cases)
    if not items:
        return DimensionScore("rules", 0.0, 0, 0)
    passed = 0
    details: list[dict[str, Any]] = []
    for case in items:
        with tempfile.TemporaryDirectory(prefix="happyclaw-rules-") as tmp:
            service = CognitionService(PathLayout(root=Path(tmp)))
            service.learn(case.documents)
            usable = {(rule.premises, rule.conclusion) for rule in service.rule_book.rules()}
            ok = usable == set(case.expected_rules)
            complete: bool | None = None
            if ok and case.goal:
                result = service.think(
                    "推导",
                    facts=case.facts,
                    goal=case.goal,
                    use_learned_rules=case.use_learned,
                    learn=False,
                )
                complete = bool(result.chain and result.chain["complete"])
                ok = complete == case.expected_complete
        passed += 1 if ok else 0
        details.append(
            {
                "id": case.id,
                "ok": ok,
                "rules": sorted(usable),
                "complete": complete,
            }
        )
    return DimensionScore(
        "rules", passed / len(items), passed, len(items), tuple(details)
    )


def evaluate_rejection(cases: Iterable[RejectionCase]) -> DimensionScore:
    """Knowledge iteration: does an arbitration verdict stick?

    Arbitration that leaves no trace is re-litigated every batch: the same
    statement is induced again at full strength and the same pair conflicts
    again. The case arbitrates a pair, re-asserts the loser, and checks the
    returned confidence — penalised unless the new evidence out-supports the
    original winner.
    """
    items = list(cases)
    if not items:
        return DimensionScore("rejection", 0.0, 0, 0)
    passed = 0
    details: list[dict[str, Any]] = []
    for case in items:
        with tempfile.TemporaryDirectory(prefix="happyclaw-reject-") as tmp:
            ledger = KnowledgeLedger(PathLayout(root=Path(tmp)))
            ledger.assert_atoms(
                [
                    KnowledgeAtom(
                        id=new_ulid(),
                        statement=statement,
                        kind="derived",
                        support=support,
                        confidence=confidence,
                    )
                    for statement, confidence, support in case.atoms
                ]
            )
            conflicts = ledger.conflicts()
            if conflicts:
                ledger.resolve(conflicts[0])
            ledger.assert_atoms(
                [
                    KnowledgeAtom(
                        id=new_ulid(),
                        statement=case.reassert,
                        kind="derived",
                        support=case.reassert_support,
                        confidence=case.reassert_confidence,
                    )
                ]
            )
            stored = next(
                (
                    atom
                    for atom in ledger.list_atoms(active_only=False, limit=200)
                    if atom.statement == case.reassert
                ),
                None,
            )
            confidence = stored.confidence if stored is not None else -1.0
            ok = abs(confidence - case.expected_confidence) < 1e-6
        passed += 1 if ok else 0
        details.append(
            {"id": case.id, "ok": ok, "confidence": round(confidence, 4)}
        )
    return DimensionScore(
        "rejection", passed / len(items), passed, len(items), tuple(details)
    )


def evaluate_derivation(cases: Iterable[DerivationCase]) -> DimensionScore:
    """Knowledge iteration: does a conclusion become a reusable premise?

    Reasoning that writes nothing down cannot compound. The case derives a
    conclusion, checks it was stored as a ``derived`` atom, then asks a second
    question that only the remembered conclusion can answer. The second turn
    must fail by default — an inference is not an observation — and succeed when
    the caller opts in, with the justification naming the inferred premise.
    """
    from happyclaw.infra.cognition.service import CognitionService

    items = list(cases)
    if not items:
        return DimensionScore("derivation", 0.0, 0, 0)
    passed = 0
    details: list[dict[str, Any]] = []
    for case in items:
        with tempfile.TemporaryDirectory(prefix="happyclaw-derive-") as tmp:
            service = CognitionService(PathLayout(root=Path(tmp)))
            rules = tuple(
                Rule.of(rule_id, premises, conclusion, confidence)
                for rule_id, premises, conclusion, confidence in case.rules
            )
            service.think("推导", facts=case.facts, rules=rules, goal=case.seed_goal)
            stored = any(
                atom.kind == "derived" and atom.statement == case.seed_goal
                for atom in service.ledger.list_atoms(limit=200)
            )
            second = service.think(
                case.probe, rules=rules, goal=case.goal, use_derived=case.use_derived
            )
        complete = bool(second.chain and second.chain["complete"])
        derived = tuple((second.justification or {}).get("derived", ()))
        ok = stored == case.expected_stored and complete == case.expected_complete
        if ok and case.expected_derived:
            ok = set(case.expected_derived) <= set(derived)
        passed += 1 if ok else 0
        details.append(
            {
                "id": case.id,
                "ok": ok,
                "stored": stored,
                "complete": complete,
                "derived": list(derived),
            }
        )
    return DimensionScore(
        "derivation", passed / len(items), passed, len(items), tuple(details)
    )


def evaluate_resume(
    cases: Iterable[ResumeCase],
    *,
    plan_factory: Callable[[], PlanStore],
) -> DimensionScore:
    """Multi-turn coherence: does an unfinished plan get continued?

    A plan that spans turns is only useful if the next turn picks up where the
    last one stopped. The case seeds an open plan with partial progress and
    checks that the probe yields exactly the remaining steps, with the finished
    ones recorded and dependencies on them dropped.
    """
    items = list(cases)
    if not items:
        return DimensionScore("resume", 0.0, 0, 0)
    passed = 0
    details: list[dict[str, Any]] = []
    for case in items:
        store = plan_factory()
        steps = tuple(
            DecisionStep(id=step_id, action=f"执行 {step_id}", rationale="")
            for step_id in case.steps
        )
        stored = store.save(DecisionPlan(task=case.task, steps=steps))
        if case.done:
            store.record(
                stored.id,
                PlanProgress(
                    task=case.task,
                    done=case.done,
                    remaining=tuple(
                        step_id for step_id in case.steps if step_id not in case.done
                    ),
                ),
            )
        matches = store.open_for(case.probe)
        remaining: list[str] = []
        done: list[str] = []
        if not case.expected_remaining:
            ok = not matches
        else:
            ok = bool(matches) and matches[0][0].id == stored.id
            if ok:
                plan = continuation(matches[0][0], matches[0][1])
                remaining = [step.id for step in plan.steps]
                done = list(plan.done)
                ok = remaining == list(case.expected_remaining)
                ok = ok and plan.resumed_from == stored.id
        passed += 1 if ok else 0
        details.append(
            {
                "id": case.id,
                "ok": ok,
                "remaining": remaining,
                "done": done,
            }
        )
    return DimensionScore("resume", passed / len(items), passed, len(items), tuple(details))


def evaluate_schema(cases: Iterable[SchemaCase]) -> DimensionScore:
    """Memory abstraction: do repeated episodes become one reusable schema?

    Without consolidation, transfer reports whichever top-k episodes recall
    returned, so a family with mixed outcomes can look uniformly successful.
    The case asserts the aggregate instead: sample count, success rate and the
    lessons the family actually taught.

    Each case runs in its own scratch store: consolidation aggregates *every*
    episode, so a shared store would let one case's family leak into the next.
    """
    items = list(cases)
    if not items:
        return DimensionScore("schema", 0.0, 0, 0)
    passed = 0
    details: list[dict[str, Any]] = []
    for case in items:
        with tempfile.TemporaryDirectory(prefix="happyclaw-schema-") as tmp:
            memory = CognitiveMemory(PathLayout(root=Path(tmp)))
            for task, outcome, lessons, success in case.episodes:
                memory.remember(
                    task=task, outcome=outcome, lessons=lessons, success=success
                )
            consolidated = memory.consolidate()
            plan = memory.transfer(case.probe)
        ok = plan.samples == case.expected_samples
        if ok:
            ok = abs(plan.success_rate - case.expected_success_rate) <= 0.01
        if ok and case.expected_lessons:
            ok = set(case.expected_lessons) <= set(plan.lessons)
        passed += 1 if ok else 0
        details.append(
            {
                "id": case.id,
                "ok": ok,
                "schemas": len(consolidated.schemas),
                "merged": consolidated.merged,
                "samples": plan.samples,
                "success_rate": round(plan.success_rate, 4),
                "lessons": list(plan.lessons),
            }
        )
    return DimensionScore("schema", passed / len(items), passed, len(items), tuple(details))


@dataclass(frozen=True)
class ReinforcementCase:
    """Recalled episodes that led to success should be easier to recall again."""

    id: str
    #: Every episode shares this task, so similarity cannot separate them.
    task: str
    episodes: int = 2
    #: Which episode is credited with a successful reuse, and how many times.
    reinforce_index: int = 0
    reinforce_times: int = 1
    #: Index that must rank first for the probe.
    expected_first: int = 0
    #: Uses the reinforced episode must have recorded (0 skips the check).
    expected_uses: int = 0
    #: Upper bound on the score gap between the reinforced and the other one.
    max_gap: float | None = None
    #: Recall from a fresh instance over the same store.
    reload: bool = False


def evaluate_reinforcement(cases: Iterable[ReinforcementCase]) -> DimensionScore:
    """Memory reinforcement: does a successful reuse make an episode win ties?

    Two episodes with the same task are equally similar, so reinforcement is
    the only thing that separates them. The cases also check the guard: salience
    is a tie-breaker, so even saturated it adds at most the salience weight,
    and it is persisted rather than held in memory.

    Each case runs in its own scratch store: recall ranks across *every*
    episode, so a shared store would let other cases' episodes crowd out the
    pair under test.
    """
    items = list(cases)
    if not items:
        return DimensionScore("reinforcement", 0.0, 0, 0)
    passed = 0
    details: list[dict[str, Any]] = []
    for case in items:
        with tempfile.TemporaryDirectory(prefix="happyclaw-reinforce-") as tmp:
            paths = PathLayout(root=Path(tmp))
            memory = CognitiveMemory(paths)
            ids = [
                memory.remember(task=case.task, outcome="完成", lessons=("经验",)).id
                for _ in range(max(case.episodes, 1))
            ]
            for _ in range(max(case.reinforce_times, 0)):
                memory.reinforce(ids[case.reinforce_index])
            reader = CognitiveMemory(paths) if case.reload else memory
            hits = reader.recall(case.task, k=len(ids))
            order = [ids.index(hit.episode.id) for hit in hits if hit.episode.id in ids]
            scores = {
                ids.index(hit.episode.id): hit.score for hit in hits if hit.episode.id in ids
            }
            ok = bool(order) and order[0] == case.expected_first
            if ok and case.expected_uses:
                stored = {episode.id: episode for episode in reader.list_episodes(limit=100)}
                ok = stored[ids[case.reinforce_index]].uses == case.expected_uses
            if ok and case.max_gap is not None:
                other = next(
                    (index for index in range(len(ids)) if index != case.reinforce_index),
                    None,
                )
                if other is not None:
                    ok = scores[case.reinforce_index] - scores[other] <= case.max_gap
        passed += 1 if ok else 0
        details.append(
            {
                "id": case.id,
                "ok": ok,
                "order": order,
                "scores": {str(key): round(value, 4) for key, value in scores.items()},
            }
        )
    return DimensionScore(
        "reinforcement", passed / len(items), passed, len(items), tuple(details)
    )


@dataclass(frozen=True)
class PlanLessonCase:
    """A tracked plan should teach memory whether it finished or failed."""

    id: str
    task: str
    #: Step ids reported as failed; empty means every step completes.
    failed: tuple[str, ...] = ()
    #: How many times the same outcomes are reported (duplicates must not spam).
    repeats: int = 1
    expected_episodes: int = 1
    expected_success: bool = True
    #: Substring a lesson of the remembered episode must contain.
    expected_lesson: str = ""
    #: Probe whose transfer must surface the lesson (empty skips the check).
    probe: str = ""


def evaluate_plan_lessons(cases: Iterable[PlanLessonCase]) -> DimensionScore:
    """Plan outcomes become experience: completion succeeds, failure warns.

    A finished plan was already remembered as a successful episode; a plan that
    hit failed steps must be remembered too, as a failed episode whose lessons
    name the broken steps, so the next similar task is warned instead of
    repeating the same procedure. Repeating the same tracking call must not
    write a second episode.
    """
    from happyclaw.infra.cognition.service import CognitionService

    items = list(cases)
    if not items:
        return DimensionScore("plan-lessons", 0.0, 0, 0)
    passed = 0
    details: list[dict[str, Any]] = []
    for case in items:
        with tempfile.TemporaryDirectory(prefix="happyclaw-plan-lessons-") as tmp:
            service = CognitionService(PathLayout(root=Path(tmp)))
            plan = DecisionPlan(
                task=case.task,
                steps=(
                    DecisionStep(id="ground", action="收集 信息", rationale=""),
                    DecisionStep(id="execute", action="执行任务", rationale=""),
                    DecisionStep(id="record", action="记录 结果", rationale=""),
                ),
            )
            stored = service.save_plan(plan)
            outcomes = [
                StepOutcome(
                    step_id=step.id,
                    status="failed" if step.id in case.failed else "done",
                    note="步骤失败" if step.id in case.failed else "",
                )
                for step in plan.steps
            ]
            for _ in range(max(case.repeats, 1)):
                service.track_stored(stored.id, outcomes)
            episodes = [
                episode
                for episode in service.memory.list_episodes(limit=100)
                if "plan" in episode.tags
            ]
            lessons = [lesson for episode in episodes for lesson in episode.lessons]
            transferred = (
                service.transfer(case.probe).lessons if case.probe else ()
            )
        ok = len(episodes) == case.expected_episodes
        if ok and episodes:
            ok = episodes[0].success == case.expected_success
        if ok and case.expected_lesson:
            ok = any(case.expected_lesson in lesson for lesson in lessons)
        if ok and case.probe:
            ok = any(case.expected_lesson in lesson for lesson in transferred)
        passed += 1 if ok else 0
        details.append(
            {
                "id": case.id,
                "ok": ok,
                "episodes": len(episodes),
                "success": episodes[0].success if episodes else None,
                "lessons": lessons,
            }
        )
    return DimensionScore(
        "plan-lessons", passed / len(items), passed, len(items), tuple(details)
    )


@dataclass(frozen=True)
class RetrievalCase:
    """Knowledge retrieval should prefer fresh evidence over stale evidence."""

    id: str
    probe: str
    #: ``(statement, confidence, age_days)`` per atom; age 0 means just written.
    atoms: tuple[tuple[str, float, int], ...]
    expected_first: str = ""


def _aged_clock(now: float, age_days: int) -> Callable[[], float]:
    """A clock that sits ``age_days`` in the past."""
    return lambda: now - age_days * 86400


def evaluate_retrieval(cases: Iterable[RetrievalCase]) -> DimensionScore:
    """Knowledge retrieval: does freshness break ties without hiding evidence?

    Each atom is written by a ledger whose clock sits ``age_days`` in the past,
    then the service retrieves with the current clock. The cases check that a
    fresh atom beats an equally confident stale one, and that a much stronger
    stale atom still wins — freshness demotes, it does not erase.
    """
    from happyclaw.infra.cognition.knowledge import KnowledgeAtom, KnowledgeLedger
    from happyclaw.infra.cognition.service import CognitionService

    items = list(cases)
    if not items:
        return DimensionScore("retrieval", 0.0, 0, 0)
    passed = 0
    details: list[dict[str, Any]] = []
    now = 1_800_000_000.0
    for case in items:
        with tempfile.TemporaryDirectory(prefix="happyclaw-retrieval-") as tmp:
            paths = PathLayout(root=Path(tmp))
            for statement, confidence, age_days in case.atoms:
                ledger = KnowledgeLedger(paths, clock=_aged_clock(now, age_days))
                ledger.assert_atoms(
                    [
                        KnowledgeAtom(
                            id="",
                            statement=statement,
                            kind="pattern",
                            support=1,
                            confidence=confidence,
                        )
                    ]
                )
            service = CognitionService(paths, clock=lambda: now)
            hits = service.relevant_knowledge(case.probe, limit=len(case.atoms))
        order = [atom.statement for atom in hits]
        ok = bool(order) and order[0] == case.expected_first
        passed += 1 if ok else 0
        details.append({"id": case.id, "ok": ok, "order": order})
    return DimensionScore("retrieval", passed / len(items), passed, len(items), tuple(details))


def _merge_dimensions(name: str, *scores: DimensionScore) -> DimensionScore:
    """Fold sub-suites into one dimension, weighting by case count.

    Partial credit must survive the merge, so the score is the case-weighted
    average rather than ``passed / total``.
    """
    total = sum(score.total for score in scores)
    if total == 0:
        return DimensionScore(name, 0.0, 0, 0)
    weighted = sum(score.score * score.total for score in scores) / total
    details = tuple(
        {"suite": score.dimension, **item} for score in scores for item in score.details
    )
    return DimensionScore(
        name,
        weighted,
        sum(score.passed for score in scores),
        total,
        details,
    )


def evaluate_self_improvement(
    cases: Iterable[ImprovementCase],
    *,
    ledger_factory: Callable[[], KnowledgeLedger],
    inductor: KnowledgeInductor | None = None,
) -> DimensionScore:
    items = list(cases)
    if not items:
        return DimensionScore("improvement", 0.0, 0, 0)
    score = 0.0
    passed = 0
    details: list[dict[str, Any]] = []
    for case in items:
        ledger = ledger_factory()
        acquired_at: int | None = None
        for index, batch in enumerate(case.batches, start=1):
            ledger.iterate(batch, inductor=inductor)
            if any(case.probe in atom.statement for atom in ledger.list_atoms()):
                acquired_at = index
                break
        if acquired_at is None:
            efficiency = 0.0
        else:
            passed += 1
            efficiency = 1.0 - (acquired_at - 1) / max(len(case.batches), 1)
        score += efficiency
        details.append(
            {
                "id": case.id,
                "acquired": acquired_at is not None,
                "batches_used": acquired_at,
                "batches": len(case.batches),
                "efficiency": round(efficiency, 4),
            }
        )
    return DimensionScore("improvement", score / len(items), passed, len(items), tuple(details))


def evaluate_promotion(
    cases: Iterable[PromotionCase],
    *,
    memory_factory: Callable[[], CognitiveMemory],
    ledger_factory: Callable[[], KnowledgeLedger],
) -> DimensionScore:
    """Experience → knowledge: how fast a repeated lesson becomes retrievable.

    Acquisition at the minimum support is full efficiency; every extra episode
    beyond it costs score, so a promotion loop that needs many repetitions is
    visible as a regression.
    """
    items = list(cases)
    if not items:
        return DimensionScore("promotion", 0.0, 0, 0)
    score = 0.0
    passed = 0
    details: list[dict[str, Any]] = []
    for case in items:
        memory = memory_factory()
        ledger = ledger_factory()
        acquired_at: int | None = None
        for index, (task, outcome, lessons) in enumerate(case.turns, start=1):
            episode = memory.remember(task=task, outcome=outcome, lessons=lessons)
            promote_lessons(memory, ledger, episode)
            if _promoted(ledger, case.probe, case.expected):
                acquired_at = index
                break
        if acquired_at is None:
            efficiency = 0.0
        else:
            passed += 1
            floor = 2  # promotion needs at least two successes
            extra = max(len(case.turns) - floor, 1)
            efficiency = 1.0 - max(acquired_at - floor, 0) / extra
        score += efficiency
        details.append(
            {
                "id": case.id,
                "acquired": acquired_at is not None,
                "episodes_used": acquired_at,
                "episodes": len(case.turns),
                "efficiency": round(efficiency, 4),
            }
        )
    return DimensionScore("promotion", score / len(items), passed, len(items), tuple(details))


def _promoted(ledger: KnowledgeLedger, probe: str, expected: str) -> bool:
    """Whether the promoted atom exists *and* is retrievable for the probe."""
    tokens = tokenize(probe)
    return any(
        expected in atom.statement and jaccard(tokens, tokenize(atom.statement)) > 0
        for atom in ledger.list_atoms()
    )


def evaluate_calibration(
    cases: Iterable[CalibrationCase],
    *,
    journal_factory: Callable[[], CalibrationJournal],
) -> DimensionScore:
    """Does the layer notice when its confidence stops matching reality?

    Each case replays a stream of stated confidences and outcomes through the
    real journal, then checks the three things calibration exists for: the
    direction of the bias, the Brier score, and the shrink factor applied to
    future answers. A journal that only counts samples, or that shrinks on two
    unlucky turns, fails the corresponding case.
    """
    items = list(cases)
    if not items:
        return DimensionScore("calibration", 0.0, 0, 0)
    passed = 0
    details: list[dict[str, Any]] = []
    for case in items:
        journal = journal_factory()
        # Cases share one scratch store, so each must start from an empty journal.
        journal.clear()
        for confidence, success in case.turns:
            journal.predict(case.id, confidence)
            journal.resolve(case.id, success=success)
        stats = journal.stats()
        bias = float(stats["bias"])
        if case.expected_bias == "over":
            ok = bias > MAX_BIAS
        elif case.expected_bias == "under":
            ok = bias < -MAX_BIAS
        else:
            ok = abs(bias) <= MAX_BIAS
        if ok and case.expected_factor is not None:
            ok = abs(float(stats["factor"]) - case.expected_factor) <= 0.01
        if ok and case.max_brier is not None:
            brier = stats["brier"]
            ok = brier is not None and float(brier) <= case.max_brier
        passed += 1 if ok else 0
        details.append(
            {
                "id": case.id,
                "ok": ok,
                "samples": stats["samples"],
                "bias": stats["bias"],
                "brier": stats["brier"],
                "factor": stats["factor"],
            }
        )
    return DimensionScore("calibration", passed / len(items), passed, len(items), tuple(details))


DEFAULT_REASONING_CASES: tuple[ReasoningCase, ...] = (
    ReasoningCase(
        id="chain-weather",
        facts=("下雨",),
        rules=(("r1", ("下雨",), "地面湿", 1.0), ("r2", ("地面湿",), "路滑", 1.0)),
        goal="路滑",
        expected=True,
        expected_rules=("r1", "r2"),
    ),
    ReasoningCase(
        id="negative-weather",
        facts=("晴天",),
        rules=(("r1", ("下雨",), "地面湿", 1.0),),
        goal="地面湿",
        expected=False,
    ),
    ReasoningCase(
        id="multi-premise",
        facts=("服务器 内存 高", "阈值 已超"),
        rules=(("r1", ("服务器 内存 高", "阈值 已超"), "需要 扩容", 1.0),),
        goal="需要 扩容",
        expected=True,
        expected_rules=("r1",),
    ),
    ReasoningCase(
        id="confidence-chain",
        facts=("监控 告警", "值班 在线"),
        fact_confidence=(0.9, 0.8),
        rules=(("r1", ("监控 告警", "值班 在线"), "已 处置", 0.9),),
        goal="已 处置",
        expected=True,
        expected_rules=("r1",),
    ),
    ReasoningCase(
        id="cycle-guard",
        facts=("a",),
        rules=(("r1", ("a",), "b", 1.0), ("r2", ("b",), "a", 1.0)),
        goal="b",
        expected=True,
        expected_rules=("r1",),
    ),
    ReasoningCase(
        # The premise is never passed in: the fuser must derive it from the
        # shared entity across the text and image percepts.
        id="cross-modal-shared-entity",
        facts=(),
        percepts=(
            ("text", "服务器 内存 告警 需要 扩容"),
            ("image", "监控截图：服务器 内存 使用率 98%"),
        ),
        rules=(("r1", ("「内存」同时出现在 text 与 image",), "多模态一致", 1.0),),
        goal="多模态一致",
        expected=True,
        expected_rules=("r1",),
    ),
    ReasoningCase(
        # Both modalities mention the same entity but report different values;
        # the premise "they disagree" must be derived, not passed in.
        id="cross-modal-conflict",
        facts=(),
        percepts=(
            ("text", "服务器 内存 使用率 98%"),
            ("image", "监控截图：服务器 内存 使用率 62%"),
        ),
        rules=(("r1", ("「使用率」在 text 与 image 上数值不一致",), "需要人工核实", 1.0),),
        goal="需要人工核实",
        expected=True,
        expected_rules=("r1",),
    ),
    ReasoningCase(
        # Two modalities reading the same entity to the same value: agreement is
        # a premise of its own, not just a shared word.
        id="cross-modal-agreement",
        facts=(),
        percepts=(
            ("text", "服务器 内存 使用率 98%"),
            ("image", "监控截图：服务器 内存 使用率 98%"),
        ),
        rules=(("r1", ("「使用率」在 text 与 image 上数值一致",), "监控一致", 1.0),),
        goal="监控一致",
        expected=True,
        expected_rules=("r1",),
    ),
    ReasoningCase(
        # The image reading is much older than the text one: the premise "the
        # image observation is stale" must be derived, not passed in.
        id="cross-modal-stale",
        facts=(),
        percepts=(
            ("text", "服务器 内存 使用率 98%", "1700000000"),
            ("image", "监控截图：服务器 内存 使用率 62%", "1699990000"),
        ),
        rules=(("r1", ("「使用率」的 image 观测已过期",), "以较新观测为准", 1.0),),
        goal="以较新观测为准",
        expected=True,
        expected_rules=("r1",),
    ),
    ReasoningCase(
        # The value moved between the two timed readings: the premise "it rose
        # from 62 to 98" must be derived, not passed in.
        id="cross-modal-trend",
        facts=(),
        percepts=(
            ("text", "服务器 内存 使用率 98%", "1700000000"),
            ("image", "监控截图：服务器 内存 使用率 62%", "1699990000"),
        ),
        rules=(("r1", ("「使用率」从 62 变为 98（image → text）",), "需要 扩容", 1.0),),
        goal="需要 扩容",
        expected=True,
        expected_rules=("r1",),
    ),
    ReasoningCase(
        # Two rules derive opposite conclusions from the same premise. The
        # engine must report the conflict instead of silently keeping one.
        id="contradiction",
        facts=("服务器 内存 高",),
        rules=(
            ("r1", ("服务器 内存 高",), "需要 扩容", 1.0),
            ("r2", ("服务器 内存 高",), "不需要 扩容", 1.0),
        ),
        goal="需要 扩容",
        expected=True,
        expected_rules=("r1",),
        expected_contradictions=(("不需要 扩容", "需要 扩容"),),
    ),
    ReasoningCase(
        # Negation in the middle of a statement still contradicts the positive
        # form: 「写入 不会 失败」 vs 「写入 失败」.
        id="contradiction-mid-sentence",
        facts=("磁盘 满",),
        rules=(
            ("r1", ("磁盘 满",), "写入 失败", 1.0),
            ("r2", ("磁盘 满",), "写入 不会 失败", 1.0),
        ),
        goal="写入 失败",
        expected=True,
        expected_rules=("r1",),
        expected_contradictions=(("写入 不会 失败", "写入 失败"),),
    ),
    ReasoningCase(
        # Not derivable — but the engine must name the missing premise instead
        # of only reporting failure.
        id="abduction-missing-premise",
        facts=("服务器 内存 高",),
        rules=(("r1", ("服务器 内存 高", "阈值 已超"), "需要 扩容", 1.0),),
        goal="需要 扩容",
        expected=False,
        expected_gaps=("阈值 已超",),
    ),
    ReasoningCase(
        # Both premises are load-bearing: dropping either breaks the proof.
        id="justification-necessary",
        facts=("服务器 内存 高", "阈值 已超"),
        rules=(("r1", ("服务器 内存 高", "阈值 已超"), "需要 扩容", 1.0),),
        goal="需要 扩容",
        expected=True,
        expected_necessary=("服务器 内存 高", "阈值 已超"),
        expected_redundant=(),
    ),
    ReasoningCase(
        # The chain cites both disk facts, but a second route reaches the same
        # conclusion, so neither is actually required.
        id="justification-redundant",
        facts=("磁盘 满", "磁盘 告警", "值班 在线"),
        rules=(
            ("r1", ("磁盘 满", "磁盘 告警"), "需要 清理", 1.0),
            ("r2", ("值班 在线",), "需要 清理", 1.0),
        ),
        goal="需要 清理",
        expected=True,
        expected_necessary=(),
        expected_redundant=("磁盘 满", "磁盘 告警"),
    ),
    ReasoningCase(
        # One premise is load-bearing, the other is replaceable: the engine must
        # tell them apart instead of listing everything the chain touched.
        id="justification-mixed",
        facts=("磁盘 满", "磁盘 告警", "值班 在线"),
        rules=(
            ("r1", ("磁盘 满",), "磁盘 异常", 1.0),
            ("r2", ("磁盘 告警", "磁盘 异常"), "需要 清理", 1.0),
            ("r3", ("值班 在线", "磁盘 异常"), "需要 清理", 1.0),
        ),
        goal="需要 清理",
        expected=True,
        expected_necessary=("磁盘 满",),
        expected_redundant=("磁盘 告警",),
    ),
)

DEFAULT_FUSION_CASES: tuple[FusionCase, ...] = (
    FusionCase(
        # The image reading is older and loses the conflict: its trust drops,
        # the newer text reading is not penalised.
        id="stale-image-loses-trust",
        rounds=(
            (
                ("text", "内存 使用率 98", 1000),
                ("image", "内存 使用率 62", 100),
            ),
        ),
        expected_penalised="image",
        expected_untouched="text",
    ),
    FusionCase(
        # Repeated stale losses stop at the floor: a late modality keeps
        # contributing instead of being silenced.
        id="repeated-stale-losses-hit-the-floor",
        rounds=tuple(
            (
                ("text", "内存 使用率 98", 1000),
                ("image", "内存 使用率 62", 100),
            )
            for _ in range(8)
        ),
        expected_penalised="image",
        expected_floor=True,
    ),
    FusionCase(
        # Three stale losses then three fresh wins: the penalty is not a life
        # sentence, the modality recovers part of its share (0.9^3 * 1.05^3).
        id="fresh-wins-restore-trust",
        rounds=(
            *(
                (
                    ("text", "内存 使用率 98", 1000),
                    ("image", "内存 使用率 62", 100),
                )
                for _ in range(3)
            ),
            *(
                (
                    ("text", "内存 使用率 62", 100),
                    ("image", "内存 使用率 98", 1000),
                )
                for _ in range(3)
            ),
        ),
        expected_penalised="image",
        expected_factor=0.8439,
    ),
)


DEFAULT_CAUSAL_CASES: tuple[CausalCase, ...] = (
    CausalCase(
        # The only route to the failure runs through the leak.
        id="counterfactual-necessary",
        observations=(
            ("内存 泄漏", "服务 重启"),
            ("内存 泄漏", "服务 重启"),
            ("服务 重启", "请求 失败"),
            ("服务 重启", "请求 失败"),
        ),
        cause="内存 泄漏",
        effect="请求 失败",
        expected_reachable=True,
        expected_necessary=True,
    ),
    CausalCase(
        # A second root still explains the failure, so the leak is not necessary.
        id="counterfactual-alternative",
        observations=(
            ("内存 泄漏", "服务 重启"),
            ("内存 泄漏", "服务 重启"),
            ("服务 重启", "请求 失败"),
            ("服务 重启", "请求 失败"),
            ("磁盘 满", "请求 失败"),
            ("磁盘 满", "请求 失败"),
        ),
        cause="内存 泄漏",
        effect="请求 失败",
        expected_reachable=True,
        expected_necessary=False,
    ),
    CausalCase(
        # No chain at all: the counterfactual is not supported.
        id="counterfactual-unrelated",
        observations=(
            ("内存 泄漏", "服务 重启"),
            ("内存 泄漏", "服务 重启"),
        ),
        cause="磁盘 满",
        effect="请求 失败",
        expected_reachable=False,
        expected_necessary=False,
    ),
)

DEFAULT_GENERALIZATION_CASES: tuple[GeneralizationCase, ...] = (
    GeneralizationCase(
        id="deploy",
        family="deploy",
        train=(("部署 服务 失败 排查", "端口被占用", ("先检查端口占用", "再回滚发布")),),
        probe="部署 新服务 失败",
        expected_lessons=("先检查端口占用", "再回滚发布"),
    ),
    GeneralizationCase(
        id="docs",
        family="docs",
        train=(("整理 文档 结构", "先列大纲再补细节", ("先列大纲",)),),
        probe="整理 项目 文档",
        expected_lessons=("先列大纲",),
    ),
    GeneralizationCase(
        id="schedule",
        family="schedule",
        train=(("安排 本周 日程", "固定会议优先", ("先排固定会议",)),),
        probe="安排 下周 日程",
        expected_lessons=("先排固定会议",),
    ),
)

DEFAULT_PROCEDURE_CASES: tuple[ProcedureCase, ...] = (
    ProcedureCase(
        id="deploy-procedure",
        family="deploy",
        train_task="部署 服务 失败 排查",
        train_steps=("核对多模态输入", "复用历史经验"),
        probe="部署 新服务 失败",
    ),
    ProcedureCase(
        id="docs-procedure",
        family="docs",
        train_task="整理 文档 结构",
        train_steps=("复用历史经验",),
        probe="整理 项目 文档",
    ),
    ProcedureCase(
        id="schedule-procedure",
        family="schedule",
        train_task="安排 本周 日程",
        train_steps=("复用历史经验",),
        probe="安排 下周 日程",
    ),
)

DEFAULT_PROOF_CASES: tuple[ProofCase, ...] = (
    ProofCase(
        # The stored chain still reproduces the conclusion.
        id="proof-reproduces-the-conclusion",
        facts=("磁盘 满",),
        rules=(("r1", ("磁盘 满",), "磁盘 异常", 1.0),),
        goal="磁盘 异常",
    ),
    ProofCase(
        # The rule now concludes something else, so the atom is unsupported.
        id="changed-rule-invalidates-the-proof",
        facts=("磁盘 满",),
        rules=(("r1", ("磁盘 满",), "磁盘 异常", 1.0),),
        goal="磁盘 异常",
        check_rules=(("r1", ("磁盘 满",), "磁盘 正常", 1.0),),
        expected_holds=False,
        expected_retired=True,
    ),
    ProofCase(
        # The rule is gone entirely.
        id="missing-rule-invalidates-the-proof",
        facts=("磁盘 满",),
        rules=(("r1", ("磁盘 满",), "磁盘 异常", 1.0),),
        goal="磁盘 异常",
        check_rules=(),
        expected_holds=False,
        expected_retired=True,
    ),
)


DEFAULT_QUESTION_CASES: tuple[QuestionCase, ...] = (
    QuestionCase(
        # A gap the reasoner reported is kept instead of thrown away.
        id="gap-becomes-an-open-question",
        facts=("现有 数据",),
        rules=(("r1", ("现有 数据", "集群 余量"), "需要 扩容", 0.9),),
        goal="需要 扩容",
        expected_open=1,
        expected_resolved=0,
    ),
    QuestionCase(
        # Induction that covers the missing premise closes the question.
        id="learning-closes-the-question",
        facts=("现有 数据",),
        rules=(("r1", ("现有 数据", "集群 余量"), "需要 扩容", 0.9),),
        goal="需要 扩容",
        documents=("集群 余量 不足", "集群 余量 报警", "集群 余量 检查"),
        expected_asked=1,
        expected_open=0,
        expected_resolved=1,
        expected_derived=True,
    ),
    QuestionCase(
        # Unrelated knowledge must not pretend to have answered the gap.
        id="unrelated-knowledge-keeps-the-question-open",
        facts=("现有 数据",),
        rules=(("r1", ("现有 数据", "集群 余量"), "需要 扩容", 0.9),),
        goal="需要 扩容",
        documents=("文档 版本 过旧", "文档 版本 缺失", "文档 版本 冲突"),
        expected_open=1,
        expected_resolved=0,
    ),
)


DEFAULT_RULE_CASES: tuple[RuleCase, ...] = (
    RuleCase(
        # The same rule stated in two documents becomes usable.
        id="repeated-rule-becomes-usable",
        documents=("如果 磁盘 满 那么 写入 失败", "如果 磁盘 满，那么 写入 失败。"),
        expected_rules=((("磁盘 满",), "写入 失败"),),
        facts=("磁盘 满",),
        goal="写入 失败",
        expected_complete=True,
    ),
    RuleCase(
        # One sentence is an anecdote, not a rule.
        id="single-mention-is-not-a-rule",
        documents=("如果 磁盘 满 那么 写入 失败",),
        expected_rules=(),
        facts=("磁盘 满",),
        goal="写入 失败",
        expected_complete=False,
    ),
    RuleCase(
        # An induced rule is weaker evidence: it is never applied silently.
        id="learned-rule-is-opt-in",
        documents=("如果 磁盘 满 那么 写入 失败", "如果 磁盘 满，那么 写入 失败。"),
        expected_rules=((("磁盘 满",), "写入 失败"),),
        facts=("磁盘 满",),
        goal="写入 失败",
        expected_complete=False,
        use_learned=False,
    ),
    RuleCase(
        # A conjunction states two premises: one of them is not enough.
        id="conjunction-rule-needs-both-premises",
        documents=(
            "如果 磁盘 满 并且 服务 停止 那么 写入 失败",
            "如果 磁盘 满 并且 服务 停止 那么 写入 失败。",
        ),
        expected_rules=((("磁盘 满", "服务 停止"), "写入 失败"),),
        facts=("磁盘 满",),
        goal="写入 失败",
        expected_complete=False,
    ),
    RuleCase(
        # With both premises present the conjunction fires.
        id="conjunction-rule-fires-with-both-premises",
        documents=(
            "如果 磁盘 满 并且 服务 停止 那么 写入 失败",
            "如果 磁盘 满 并且 服务 停止 那么 写入 失败。",
        ),
        expected_rules=((("磁盘 满", "服务 停止"), "写入 失败"),),
        facts=("磁盘 满", "服务 停止"),
        goal="写入 失败",
        expected_complete=True,
    ),
    RuleCase(
        # 「或」 means either condition is enough: it becomes two rules.
        id="disjunction-rule-fires-with-either-premise",
        documents=(
            "如果 磁盘 满 或 服务 停止 那么 写入 失败",
            "如果 磁盘 满 或 服务 停止 那么 写入 失败。",
        ),
        expected_rules=(
            (("磁盘 满",), "写入 失败"),
            (("服务 停止",), "写入 失败"),
        ),
        facts=("磁盘 满",),
        goal="写入 失败",
        expected_complete=True,
    ),
    RuleCase(
        # Neither alternative is present, so the conclusion still cannot fire.
        id="disjunction-rule-needs-at-least-one-premise",
        documents=(
            "如果 磁盘 满 或 服务 停止 那么 写入 失败",
            "如果 磁盘 满 或 服务 停止 那么 写入 失败。",
        ),
        expected_rules=(
            (("磁盘 满",), "写入 失败"),
            (("服务 停止",), "写入 失败"),
        ),
        facts=("网络 正常",),
        goal="写入 失败",
        expected_complete=False,
    ),
)


DEFAULT_REJECTION_CASES: tuple[RejectionCase, ...] = (
    RejectionCase(
        # The loser comes back at half strength instead of full strength.
        id="rejected-statement-returns-weaker",
        atoms=(("需要 扩容", 0.9, 3), ("不需要 扩容", 0.6, 1)),
        reassert="不需要 扩容",
        reassert_confidence=0.6,
        reassert_support=1,
        expected_confidence=0.3,
    ),
    RejectionCase(
        # New evidence that out-supports the original winner lifts the penalty.
        id="stronger-evidence-lifts-the-penalty",
        atoms=(("需要 扩容", 0.9, 3), ("不需要 扩容", 0.6, 1)),
        reassert="不需要 扩容",
        reassert_confidence=0.6,
        reassert_support=10,
        expected_confidence=0.6,
    ),
    RejectionCase(
        # A statement that never lost is not penalised.
        id="unrelated-statement-is-not-penalised",
        atoms=(("需要 扩容", 0.9, 3), ("不需要 扩容", 0.6, 1)),
        reassert="磁盘 满",
        reassert_confidence=0.8,
        reassert_support=2,
        expected_confidence=0.8,
    ),
)


DEFAULT_CONFLICT_CASES: tuple[ConflictCase, ...] = (
    ConflictCase(
        # The confident atom wins; the other is deprecated, not deleted.
        id="conflict-arbitrated-by-confidence",
        atoms=(("需要 扩容", 0.9, 3), ("不需要 扩容", 0.6, 1)),
        expected_conflicts=1,
        expected_winner="需要 扩容",
    ),
    ConflictCase(
        # Equal confidence: support decides.
        id="conflict-arbitrated-by-support",
        atoms=(("需要 扩容", 0.8, 1), ("不需要 扩容", 0.8, 5)),
        expected_conflicts=1,
        expected_winner="不需要 扩容",
    ),
    ConflictCase(
        # Unrelated statements are not a conflict.
        id="no-false-conflict",
        atoms=(("需要 扩容", 0.9, 3), ("磁盘 满", 0.8, 2)),
        expected_conflicts=0,
    ),
    ConflictCase(
        # Mid-sentence negation is a conflict too: 「服务 未启动」 vs 「服务 启动」.
        id="conflict-mid-sentence-negation",
        atoms=(("服务 启动", 0.9, 3), ("服务 未启动", 0.6, 1)),
        expected_conflicts=1,
        expected_winner="服务 启动",
    ),
)


DEFAULT_DERIVATION_CASES: tuple[DerivationCase, ...] = (
    DerivationCase(
        # The conclusion is remembered and then used to derive a new one.
        id="derived-closes-the-loop",
        facts=("磁盘 满",),
        rules=(
            ("r1", ("磁盘 满",), "磁盘 异常", 1.0),
            ("r2", ("磁盘 异常",), "需要 清理", 1.0),
        ),
        seed_goal="磁盘 异常",
        probe="磁盘 异常 时 是否 需要 清理",
        goal="需要 清理",
        use_derived=True,
        expected_complete=True,
        expected_derived=("磁盘 异常",),
    ),
    DerivationCase(
        # An inference is not an observation: without opting in it is not a premise.
        id="derived-is-not-a-premise-by-default",
        facts=("磁盘 满",),
        rules=(
            ("r1", ("磁盘 满",), "磁盘 异常", 1.0),
            ("r2", ("磁盘 异常",), "需要 清理", 1.0),
        ),
        seed_goal="磁盘 异常",
        probe="磁盘 异常 时 是否 需要 清理",
        goal="需要 清理",
        use_derived=False,
        expected_complete=False,
    ),
    DerivationCase(
        # A weak chain is not worth remembering.
        id="low-confidence-is-not-remembered",
        facts=("磁盘 满",),
        rules=(
            ("r1", ("磁盘 满",), "磁盘 异常", 0.5),
            ("r2", ("磁盘 异常",), "需要 清理", 1.0),
        ),
        seed_goal="磁盘 异常",
        probe="磁盘 异常 时 是否 需要 清理",
        goal="需要 清理",
        use_derived=True,
        expected_stored=False,
        expected_complete=False,
    ),
)


DEFAULT_RESUME_CASES: tuple[ResumeCase, ...] = (
    ResumeCase(
        # Two of four steps already ran: the continuation is the other two.
        id="resume-partial",
        task="部署 服务 失败 排查",
        steps=("ground", "recall", "execute", "record"),
        done=("ground", "recall"),
        probe="部署 新服务 失败",
        expected_remaining=("execute", "record"),
    ),
    ResumeCase(
        # A finished plan is a procedure, not work to continue.
        id="resume-complete-is-not-resumed",
        task="整理 文档 结构",
        steps=("ground", "execute"),
        done=("ground", "execute"),
        probe="整理 项目 文档",
        expected_remaining=(),
    ),
    ResumeCase(
        # An unrelated task must not hijack someone else's open plan.
        id="resume-unrelated-task",
        task="部署 服务 失败 排查",
        steps=("ground", "execute"),
        done=("ground",),
        probe="安排 下周 日程",
        expected_remaining=(),
    ),
)


DEFAULT_SCHEMA_CASES: tuple[SchemaCase, ...] = (
    SchemaCase(
        # Six near-identical episodes, four of which succeeded. Recall with k=3
        # can return only successes; the schema must report 4/6.
        id="deploy-schema",
        episodes=tuple(
            ("部署 服务 失败 排查", "端口被占用", ("先检查端口占用",), index < 4)
            for index in range(6)
        ),
        probe="部署 新服务 失败",
        expected_samples=6,
        expected_success_rate=4 / 6,
        expected_lessons=("先检查端口占用",),
    ),
    SchemaCase(
        id="docs-schema",
        episodes=(
            ("整理 文档 结构", "先列大纲", ("先列大纲",), True),
            ("整理 文档 结构", "先列大纲", ("先列大纲",), True),
            ("整理 文档 结构", "先列大纲", ("先列大纲",), False),
        ),
        probe="整理 项目 文档",
        expected_samples=3,
        expected_success_rate=2 / 3,
        expected_lessons=("先列大纲",),
    ),
    SchemaCase(
        # One episode is an anecdote: no schema, so transfer falls back to it.
        id="singleton-stays-an-episode",
        episodes=(("安排 本周 日程", "固定会议优先", ("先排固定会议",), True),),
        probe="安排 下周 日程",
        expected_samples=1,
        expected_success_rate=1.0,
        expected_lessons=("先排固定会议",),
    ),
)


DEFAULT_REINFORCEMENT_CASES: tuple[ReinforcementCase, ...] = (
    ReinforcementCase(
        # Two equally similar episodes; only the one that was recalled and
        # followed by success is reinforced, so it must win the tie.
        id="reinforced-episode-wins-the-tie",
        task="部署 服务 失败 排查",
        reinforce_index=0,
        reinforce_times=1,
        expected_first=0,
        expected_uses=1,
    ),
    ReinforcementCase(
        # Salience is a tie-breaker, not a takeover: even saturated, it adds
        # at most the salience weight to the score.
        id="reinforcement-is-bounded",
        task="整理 文档 结构",
        reinforce_index=0,
        reinforce_times=20,
        expected_first=0,
        expected_uses=20,
        max_gap=0.06,
    ),
    ReinforcementCase(
        # Reinforcement is persisted, not in-memory: a fresh instance reads it.
        id="reinforcement-persists",
        task="安排 本周 日程",
        reinforce_index=0,
        reinforce_times=1,
        expected_first=0,
        expected_uses=1,
        reload=True,
    ),
)


DEFAULT_RETRIEVAL_CASES: tuple[RetrievalCase, ...] = (
    RetrievalCase(
        # Same tokens, same confidence: the fresh atom wins the tie.
        id="fresher-atom-wins-the-tie",
        probe="部署 失败 排查",
        atoms=(("部署 失败 排查", 0.8, 60), ("排查 部署 失败", 0.8, 0)),
        expected_first="排查 部署 失败",
    ),
    RetrievalCase(
        # Freshness demotes, it does not erase: a much stronger stale atom
        # still outranks a weak fresh one.
        id="confidence-still-dominates",
        probe="部署 失败 排查",
        atoms=(("部署 失败 排查", 0.9, 60), ("排查 部署 失败", 0.5, 0)),
        expected_first="部署 失败 排查",
    ),
)


DEFAULT_PLAN_LESSON_CASES: tuple[PlanLessonCase, ...] = (
    PlanLessonCase(
        # A failed step becomes a warning the next similar task receives, and
        # repeating the same tracking call does not write a second episode.
        id="failed-plan-becomes-a-warning",
        task="部署 服务 失败 排查",
        failed=("execute",),
        repeats=2,
        expected_episodes=1,
        expected_success=False,
        expected_lesson="步骤「执行任务」失败",
        probe="部署 新服务 失败",
    ),
    PlanLessonCase(
        # A plan that runs to the end is still remembered as a success.
        id="completed-plan-becomes-a-success",
        task="整理 文档 结构",
        expected_episodes=1,
        expected_success=True,
        expected_lesson="收集 信息",
    ),
)


DEFAULT_IMPROVEMENT_CASES: tuple[ImprovementCase, ...] = (
    ImprovementCase(
        id="deploy-pattern",
        batches=(
            ("部署 失败 重试", "部署 超时 重试"),
            ("部署 失败 回滚", "部署 失败 重试 日志"),
        ),
        probe="部署 失败",
    ),
    ImprovementCase(
        id="approval-pattern",
        batches=(
            ("预算 审批 超时", "预算 审批 驳回"),
            ("预算 审批 流程", "预算 审批 优化"),
        ),
        probe="预算 审批",
    ),
)


DEFAULT_PROMOTION_CASES: tuple[PromotionCase, ...] = (
    PromotionCase(
        id="deploy-lesson",
        turns=(
            ("部署 服务 失败 排查", "端口被占用", ("先检查端口占用",)),
            ("部署 服务 失败 排查", "端口被占用", ("先检查端口占用",)),
            ("部署 服务 失败 排查", "端口被占用", ("先检查端口占用",)),
        ),
        probe="部署 新服务 失败",
        expected="先检查端口占用",
    ),
    PromotionCase(
        id="docs-lesson",
        turns=(
            ("整理 文档 结构", "先列大纲", ("先列大纲",)),
            ("整理 文档 结构", "先列大纲", ("先列大纲",)),
        ),
        probe="整理 项目 文档",
        expected="先列大纲",
    ),
)


DEFAULT_CALIBRATION_CASES: tuple[CalibrationCase, ...] = (
    CalibrationCase(
        # Four turns claim 0.9 and all fail: the layer must notice.
        id="overconfident-shrinks",
        turns=((0.9, False),) * 4,
        expected_factor=0.5,
        expected_bias="over",
        max_brier=0.81,
    ),
    CalibrationCase(
        # 0.75 stated, 3 of 4 succeed: honest, so nothing is shrunk.
        id="calibrated-holds",
        turns=((0.75, True), (0.75, True), (0.75, True), (0.75, False)),
        expected_factor=1.0,
        expected_bias="calibrated",
        max_brier=0.8,
    ),
    CalibrationCase(
        # 0.2 stated, all succeed: recorded, but confidence is not inflated.
        id="underconfident-recorded",
        turns=((0.2, True),) * 4,
        expected_factor=1.0,
        expected_bias="under",
    ),
    CalibrationCase(
        # Two failures are not enough evidence to rewrite confidence.
        id="too-few-samples",
        turns=((0.9, False), (0.9, False)),
        expected_factor=1.0,
        expected_bias="over",
    ),
)


class BenchmarkSuite:
    """Run all three dimensions and aggregate one report."""

    def __init__(
        self,
        *,
        reasoning_cases: Sequence[ReasoningCase] = DEFAULT_REASONING_CASES,
        fusion_cases: Sequence[FusionCase] = DEFAULT_FUSION_CASES,
        causal_cases: Sequence[CausalCase] = DEFAULT_CAUSAL_CASES,
        generalization_cases: Sequence[GeneralizationCase] = DEFAULT_GENERALIZATION_CASES,
        procedure_cases: Sequence[ProcedureCase] = DEFAULT_PROCEDURE_CASES,
        resume_cases: Sequence[ResumeCase] = DEFAULT_RESUME_CASES,
        schema_cases: Sequence[SchemaCase] = DEFAULT_SCHEMA_CASES,
        reinforcement_cases: Sequence[ReinforcementCase] = DEFAULT_REINFORCEMENT_CASES,
        retrieval_cases: Sequence[RetrievalCase] = DEFAULT_RETRIEVAL_CASES,
        plan_lesson_cases: Sequence[PlanLessonCase] = DEFAULT_PLAN_LESSON_CASES,
        improvement_cases: Sequence[ImprovementCase] = DEFAULT_IMPROVEMENT_CASES,
        derivation_cases: Sequence[DerivationCase] = DEFAULT_DERIVATION_CASES,
        conflict_cases: Sequence[ConflictCase] = DEFAULT_CONFLICT_CASES,
        rejection_cases: Sequence[RejectionCase] = DEFAULT_REJECTION_CASES,
        proof_cases: Sequence[ProofCase] = DEFAULT_PROOF_CASES,
        question_cases: Sequence[QuestionCase] = DEFAULT_QUESTION_CASES,
        rule_cases: Sequence[RuleCase] = DEFAULT_RULE_CASES,
        promotion_cases: Sequence[PromotionCase] = DEFAULT_PROMOTION_CASES,
        calibration_cases: Sequence[CalibrationCase] = DEFAULT_CALIBRATION_CASES,
        inductor: KnowledgeInductor | None = None,
    ) -> None:
        self._reasoning_cases = tuple(reasoning_cases)
        self._fusion_cases = tuple(fusion_cases)
        self._causal_cases = tuple(causal_cases)
        self._generalization_cases = tuple(generalization_cases)
        self._procedure_cases = tuple(procedure_cases)
        self._resume_cases = tuple(resume_cases)
        self._schema_cases = tuple(schema_cases)
        self._reinforcement_cases = tuple(reinforcement_cases)
        self._retrieval_cases = tuple(retrieval_cases)
        self._plan_lesson_cases = tuple(plan_lesson_cases)
        self._improvement_cases = tuple(improvement_cases)
        self._derivation_cases = tuple(derivation_cases)
        self._conflict_cases = tuple(conflict_cases)
        self._rejection_cases = tuple(rejection_cases)
        self._proof_cases = tuple(proof_cases)
        self._question_cases = tuple(question_cases)
        self._rule_cases = tuple(rule_cases)
        self._promotion_cases = tuple(promotion_cases)
        self._calibration_cases = tuple(calibration_cases)
        self._inductor = inductor

    def run(
        self,
        *,
        memory_factory: Callable[[], CognitiveMemory],
        ledger_factory: Callable[[], KnowledgeLedger],
        plan_factory: Callable[[], PlanStore],
        calibration_factory: Callable[[], CalibrationJournal],
    ) -> BenchmarkReport:
        # Each dimension folds its sub-suites: rules + counterfactuals for
        # reasoning, lessons + procedures for generalisation.
        reasoning = _merge_dimensions(
            "reasoning",
            evaluate_reasoning(self._reasoning_cases),
            evaluate_fusion(self._fusion_cases),
            evaluate_causal(self._causal_cases),
        )
        generalization = _merge_dimensions(
            "generalization",
            evaluate_generalization(
                self._generalization_cases, memory_factory=memory_factory
            ),
            evaluate_procedure(self._procedure_cases, plan_factory=plan_factory),
            evaluate_resume(self._resume_cases, plan_factory=plan_factory),
            evaluate_schema(self._schema_cases),
            evaluate_reinforcement(self._reinforcement_cases),
            evaluate_plan_lessons(self._plan_lesson_cases),
        )
        improvement = _merge_dimensions(
            "improvement",
            evaluate_self_improvement(
                self._improvement_cases,
                ledger_factory=ledger_factory,
                inductor=self._inductor,
            ),
            evaluate_promotion(
                self._promotion_cases,
                memory_factory=memory_factory,
                ledger_factory=ledger_factory,
            ),
            evaluate_calibration(
                self._calibration_cases, journal_factory=calibration_factory
            ),
            evaluate_derivation(self._derivation_cases),
            evaluate_conflict(self._conflict_cases),
            evaluate_rejection(self._rejection_cases),
            evaluate_proof(self._proof_cases),
            evaluate_questions(self._question_cases),
            evaluate_rule_learning(self._rule_cases),
            evaluate_retrieval(self._retrieval_cases),
        )
        overall = (
            WEIGHTS["reasoning"] * reasoning.score
            + WEIGHTS["generalization"] * generalization.score
            + WEIGHTS["improvement"] * improvement.score
        )
        return BenchmarkReport(
            reasoning=reasoning,
            generalization=generalization,
            improvement=improvement,
            overall=overall,
        )


def save_report(paths: PathLayout, report: BenchmarkReport) -> str:
    store = JsonStore(cognition_root(paths) / "benchmarks")
    base = f"benchmark-{report.created_at}"
    name = f"{base}.json"
    # Two runs can land in the same second; keep both so the trend keeps a
    # baseline instead of silently overwriting it.
    suffix = 1
    while store.path(name).exists():
        name = f"{base}-{suffix}.json"
        suffix += 1
    store.write(name, report.to_dict())
    return name


__all__ = [
    "DEFAULT_CALIBRATION_CASES",
    "DEFAULT_CAUSAL_CASES",
    "DEFAULT_CONFLICT_CASES",
    "DEFAULT_DERIVATION_CASES",
    "DEFAULT_GENERALIZATION_CASES",
    "DEFAULT_FUSION_CASES",
    "DEFAULT_IMPROVEMENT_CASES",
    "DEFAULT_PLAN_LESSON_CASES",
    "DEFAULT_PROCEDURE_CASES",
    "DEFAULT_PROOF_CASES",
    "DEFAULT_PROMOTION_CASES",
    "DEFAULT_QUESTION_CASES",
    "DEFAULT_REASONING_CASES",
    "DEFAULT_REINFORCEMENT_CASES",
    "DEFAULT_RETRIEVAL_CASES",
    "DEFAULT_REJECTION_CASES",
    "DEFAULT_RESUME_CASES",
    "DEFAULT_RULE_CASES",
    "DEFAULT_SCHEMA_CASES",
    "REGRESSION_THRESHOLD",
    "BenchmarkReport",
    "BenchmarkSuite",
    "BenchmarkTrend",
    "CalibrationCase",
    "CausalCase",
    "ConflictCase",
    "DerivationCase",
    "DimensionDelta",
    "DimensionScore",
    "FusionCase",
    "GeneralizationCase",
    "ImprovementCase",
    "PlanLessonCase",
    "ProcedureCase",
    "ProofCase",
    "PromotionCase",
    "QuestionCase",
    "ReasoningCase",
    "ReinforcementCase",
    "RetrievalCase",
    "RejectionCase",
    "ResumeCase",
    "RuleCase",
    "SchemaCase",
    "evaluate_causal",
    "evaluate_calibration",
    "evaluate_conflict",
    "evaluate_derivation",
    "evaluate_fusion",
    "evaluate_generalization",
    "evaluate_plan_lessons",
    "evaluate_procedure",
    "evaluate_proof",
    "evaluate_promotion",
    "evaluate_questions",
    "evaluate_reasoning",
    "evaluate_reinforcement",
    "evaluate_retrieval",
    "evaluate_rejection",
    "evaluate_rule_learning",
    "evaluate_resume",
    "evaluate_schema",
    "evaluate_self_improvement",
    "save_report",
]
