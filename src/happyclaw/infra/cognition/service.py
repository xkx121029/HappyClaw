"""Cognitive service: fuse, remember, induce, reason — in one turn.

The service is the composition point of the layer. It owns no model: fusion,
memory, knowledge and reasoning are deterministic, and the LLM (when present)
only consumes :class:`CognitionResult` to phrase an answer.
"""

from __future__ import annotations

import tempfile
import time
from collections.abc import Callable, Iterable, Sequence
from dataclasses import dataclass, replace
from pathlib import Path
from typing import Any

from happyclaw.infra.cognition.autolearn import AutoLearner
from happyclaw.infra.cognition.calibration import CalibrationJournal
from happyclaw.infra.cognition.causal_journal import CausalJournal, CausalObservation
from happyclaw.infra.cognition.evaluation import (
    BenchmarkReport,
    BenchmarkSuite,
    save_report,
)
from happyclaw.infra.cognition.feedback import LessonFeedback
from happyclaw.infra.cognition.fusion import Embedder, MultimodalFuser
from happyclaw.infra.cognition.knowledge import (
    KnowledgeAtom,
    KnowledgeConflict,
    KnowledgeDelta,
    KnowledgeInductor,
    KnowledgeLedger,
    find_conflicts,
)
from happyclaw.infra.cognition.memory import CognitiveMemory, Episode, TransferPlan
from happyclaw.infra.cognition.paths import cognition_root
from happyclaw.infra.cognition.planner import (
    DecisionPlan,
    DecisionPlanner,
    PlanProgress,
    PlanTemplate,
    ReplanResult,
    StepOutcome,
    split_task,
)
from happyclaw.infra.cognition.plans import PlanStore, StoredPlan, continuation
from happyclaw.infra.cognition.promotion import promote_lessons
from happyclaw.infra.cognition.questions import OpenQuestion, QuestionBook
from happyclaw.infra.cognition.reasoning import (
    CausalModel,
    Fact,
    Gap,
    ReasoningChain,
    ReasoningEngine,
    ReasoningStep,
    Rule,
)
from happyclaw.infra.cognition.registry import (
    Capability,
    CapabilityRegistry,
    ModuleHealth,
    Probe,
)
from happyclaw.infra.cognition.rules import RuleBook
from happyclaw.infra.cognition.schema import Modality, Percept, UnifiedContext
from happyclaw.infra.cognition.trust import ModalityTrust
from happyclaw.infra.cognition.vectors import jaccard, tokenize
from happyclaw.infra.evolution.storage import JsonStore
from happyclaw.infra.utils.paths import PathLayout
from happyclaw.infra.utils.ulid import new_ulid

#: A conclusion is only worth remembering when the chain is this confident.
DERIVE_THRESHOLD = 0.8

#: Knowledge retrieval freshness: halves every 30 days, floored so old but
#: relevant knowledge still surfaces instead of disappearing.
KNOWLEDGE_HALF_LIFE = 30 * 24 * 3600.0
KNOWLEDGE_FRESH_FLOOR = 0.5


@dataclass(frozen=True)
class ProofCheck:
    """Whether a derived atom's stored chain still reproduces its conclusion."""

    atom_id: str
    holds: bool
    missing_rules: tuple[str, ...] = ()
    detail: str = ""

    def to_dict(self) -> dict[str, Any]:
        return {
            "atom_id": self.atom_id,
            "holds": self.holds,
            "missing_rules": list(self.missing_rules),
            "detail": self.detail,
        }


@dataclass(frozen=True)
class CognitionResult:
    task: str
    answer: str
    confidence: float
    context: dict[str, Any]
    memory: dict[str, Any]
    knowledge: tuple[dict[str, Any], ...] = ()
    chain: dict[str, Any] | None = None
    warnings: tuple[str, ...] = ()
    #: Premises the goal still needs when the chain is incomplete.
    gaps: tuple[dict[str, Any], ...] = ()
    #: Which premises the conclusion actually depends on (necessary vs redundant).
    justification: dict[str, Any] | None = None
    #: Id of the knowledge atom this turn's conclusion was remembered as.
    derived: str | None = None
    #: Ids of the open questions this turn recorded for its unresolved gaps.
    questions: tuple[str, ...] = ()

    def to_dict(self) -> dict[str, Any]:
        return {
            "task": self.task,
            "answer": self.answer,
            "confidence": round(self.confidence, 4),
            "context": self.context,
            "memory": self.memory,
            "knowledge": list(self.knowledge),
            "chain": self.chain,
            "warnings": list(self.warnings),
            "gaps": list(self.gaps),
            "justification": self.justification,
            "derived": self.derived,
            "questions": list(self.questions),
        }


def _optional_float(value: Any) -> float | None:
    if value is None or value == "":
        return None
    try:
        return float(value)
    except (TypeError, ValueError):
        return None


def _probe_fusion(service: CognitionService) -> ModuleHealth:
    context = service.fusion.fuse(
        [
            Percept(id="probe-text", modality=Modality.TEXT, content="探针 内存 告警"),
            Percept(id="probe-image", modality=Modality.IMAGE, content="探针 内存 告警"),
        ]
    )
    ok = bool(context.text) and context.confidence > 0
    return ModuleHealth(
        ok=ok,
        detail="两路感知融合成功" if ok else "融合结果为空",
        metrics={
            "percepts": len(context.percepts),
            "links": len(context.links),
            "trust_adjusted": service.trust.stats()["adjusted"],
        },
    )


def _probe_memory(service: CognitionService) -> ModuleHealth:
    stats = service.memory.stats()
    return ModuleHealth(ok=True, detail="记忆可读", metrics=stats)


def _probe_knowledge(service: CognitionService) -> ModuleHealth:
    stats = service.ledger.stats()
    stats["rules"] = service.rule_book.stats()["usable"]
    return ModuleHealth(ok=True, detail="知识账本可读", metrics=stats)


def _probe_reasoning(service: CognitionService) -> ModuleHealth:
    engine = ReasoningEngine(
        [Fact.of("探针 前提")], [Rule.of("probe", ("探针 前提",), "探针 结论")]
    )
    chain = engine.query("探针 结论")
    justification = engine.justification("探针 结论")
    ok = chain.complete and justification.necessary == ("探针 前提",)
    return ModuleHealth(
        ok=ok,
        detail="推理链与最小解释一致" if ok else "推理探针未通过",
        metrics={"steps": len(chain.steps), "necessary": len(justification.necessary)},
    )


def _probe_planning(service: CognitionService) -> ModuleHealth:
    parts = split_task("部署 服务 并 整理 文档")
    ok = len(parts) == 2
    return ModuleHealth(
        ok=ok,
        detail="任务可拆分" if ok else "任务拆分失败",
        metrics={"parts": len(parts)},
    )


def _probe_calibration(service: CognitionService) -> ModuleHealth:
    stats = service.calibration.stats()
    return ModuleHealth(
        ok=True,
        detail="校准日志可读",
        metrics={"samples": stats["samples"], "factor": stats["factor"]},
    )


def _probe_benchmark(service: CognitionService) -> ModuleHealth:
    reports = service.benchmark_history(limit=1)
    return ModuleHealth(
        ok=True, detail="基准历史可读", metrics={"reports": len(reports)}
    )


def _probe_questions(service: CognitionService) -> ModuleHealth:
    stats = service.questions.stats()
    return ModuleHealth(
        ok=True,
        detail="缺口登记簿可读写",
        metrics={"open": stats["open"], "resolved": stats["resolved"]},
    )


def default_registry(service: CognitionService | None = None) -> CapabilityRegistry:
    """The built-in modules, each with a probe that proves it still works.

    Without a *service* the modules are declared but unprobed; the service
    passes itself so ``/status`` reports real health instead of a claim.
    """

    def probe(fn: Callable[[CognitionService], ModuleHealth]) -> Probe | None:
        if service is None:
            return None
        return lambda: fn(service)

    registry = CapabilityRegistry()
    registry.register(
        Capability(
            name="multimodal-fusion",
            version="1.0",
            description="把文本/图像/音频/视频/文件/结构化输入融合成统一上下文",
            probe=probe(_probe_fusion),
        )
    )
    registry.register(
        Capability(
            name="episodic-memory",
            version="1.0",
            description="长期任务记忆、图式抽象与跨任务经验迁移",
            requires=("multimodal-fusion",),
            probe=probe(_probe_memory),
        )
    )
    registry.register(
        Capability(
            name="knowledge-induction",
            version="1.0",
            description="从无标注文档归纳实体与共现模式并版本化",
            probe=probe(_probe_knowledge),
        )
    )
    registry.register(
        Capability(
            name="explainable-reasoning",
            version="1.0",
            description="前向推理链、最小解释与因果干预/反事实查询",
            requires=("multimodal-fusion", "episodic-memory"),
            probe=probe(_probe_reasoning),
        )
    )
    registry.register(
        Capability(
            name="multi-step-planning",
            version="1.0",
            description="把感知/经验/知识/推理链编排成带依赖与置信度的多步决策",
            requires=("explainable-reasoning", "episodic-memory"),
            probe=probe(_probe_planning),
        )
    )
    registry.register(
        Capability(
            name="confidence-calibration",
            version="1.0",
            description="用真实结果校准置信度，过度自信时自动收缩",
            requires=("explainable-reasoning",),
            probe=probe(_probe_calibration),
        )
    )
    registry.register(
        Capability(
            name="cognitive-benchmark",
            version="1.0",
            description="推理准确率/任务泛化/自改进效率三维度基准",
            requires=("explainable-reasoning", "knowledge-induction"),
            probe=probe(_probe_benchmark),
        )
    )
    registry.register(
        Capability(
            name="gap-questioning",
            version="1.0",
            description="把推理缺口登记为开放问题，新知识覆盖前提时自动结算",
            requires=("explainable-reasoning", "knowledge-induction"),
            probe=probe(_probe_questions),
        )
    )
    return registry


class CognitionService:
    """Compose fusion, memory, knowledge and reasoning for one agent turn."""

    def __init__(
        self,
        paths: PathLayout,
        *,
        embedder: Embedder | None = None,
        fusion: MultimodalFuser | None = None,
        memory: CognitiveMemory | None = None,
        ledger: KnowledgeLedger | None = None,
        feedback: LessonFeedback | None = None,
        causal_journal: CausalJournal | None = None,
        calibration: CalibrationJournal | None = None,
        questions: QuestionBook | None = None,
        rule_book: RuleBook | None = None,
        trust: ModalityTrust | None = None,
        registry: CapabilityRegistry | None = None,
        modules: Sequence[Capability] = (),
        benchmark: BenchmarkSuite | None = None,
        planner: DecisionPlanner | None = None,
        clock: Callable[[], float] = time.time,
    ) -> None:
        self.paths = paths
        self._clock = clock
        self.trust = trust or ModalityTrust(paths, clock=clock)
        self.fusion = fusion or MultimodalFuser(embedder=embedder, trust=self.trust)
        self.memory = memory or CognitiveMemory(paths, embedder=embedder, clock=clock)
        self.ledger = ledger or KnowledgeLedger(paths, clock=clock)
        self.feedback = feedback or LessonFeedback(paths, clock=clock)
        self.causal_journal = causal_journal or CausalJournal(paths, clock=clock)
        self.calibration = calibration or CalibrationJournal(paths, clock=clock)
        self.questions = questions or QuestionBook(paths, clock=clock)
        self.rule_book = rule_book or RuleBook(paths, clock=clock)
        self.registry = registry or default_registry(self)
        # Extra modules are composed in, not hardcoded: a plugin can be added
        # without editing this class, and its dependencies may arrive later.
        for module in modules:
            self.registry.register(module, allow_missing=True)
        self.benchmark_suite = benchmark or BenchmarkSuite(inductor=KnowledgeInductor())
        self.planner = planner or DecisionPlanner()
        self.plans = PlanStore(paths, clock=clock)

    def register_module(self, capability: Capability) -> Capability:
        """Plug in a new capability at runtime.

        Dependencies may arrive later: the snapshot reports the gap instead of
        refusing the registration, so a plugin can load before its base.
        """
        return self.registry.register(capability, allow_missing=True)

    # -- perception -------------------------------------------------------

    def ingest(self, percepts: Iterable[Percept]) -> UnifiedContext:
        return self.fusion.fuse(percepts)

    # -- memory -----------------------------------------------------------

    def remember(
        self,
        *,
        task: str,
        outcome: str,
        lessons: Sequence[str] = (),
        tags: Sequence[str] = (),
        success: bool = True,
        agent_id: str = "",
    ) -> Episode:
        episode = self.memory.remember(
            task=task,
            outcome=outcome,
            lessons=lessons,
            tags=tags,
            success=success,
            agent_id=agent_id,
        )
        promote_lessons(self.memory, self.ledger, episode)
        # A successful lesson may be exactly the premise an earlier turn was
        # missing, so the question book is checked after every write.
        self._close_questions()
        # The episode is the outcome that judges the confidence stated for this
        # task, so calibration is resolved here rather than at prediction time.
        self.calibration.resolve(task, success=success)
        return episode

    def transfer(self, task: str, *, k: int = 3) -> TransferPlan:
        """Cross-task transfer with lessons ranked by their track record."""
        plan = self.memory.transfer(task, k=k)
        if not plan.lessons:
            return plan
        return replace(plan, lessons=tuple(self.feedback.rank(plan.lessons)))

    def reinforce(self, episode_ids: Iterable[str]) -> list[Episode]:
        """Credit episodes whose transferred lessons were followed by success."""
        out: list[Episode] = []
        for episode_id in dict.fromkeys(episode_ids):
            updated = self.memory.reinforce(episode_id)
            if updated is not None:
                out.append(updated)
        return out

    # -- knowledge --------------------------------------------------------

    def learn(
        self,
        documents: Iterable[str],
        *,
        inductor: KnowledgeInductor | None = None,
    ) -> KnowledgeDelta:
        # Forgetting is a knowledge update too: the threshold follows the
        # benchmark, so a regression in acquisition slows the forgetting down.
        policy = self.decay_policy()
        docs = list(documents)
        delta = self.ledger.iterate(
            docs, inductor=inductor, max_unseen=policy["max_unseen"]
        )
        # Documents state rules as well as patterns: 「如果 磁盘 满 那么 写入 失败」
        # is a premise the reasoner can use once enough documents agree.
        self.rule_book.ingest(docs)
        # Induction finally has a criterion for usefulness: new atoms that
        # cover a premise the layer had asked for close that question.
        self._close_questions()
        return delta

    def _close_questions(
        self, sources: Iterable[tuple[str, str]] | None = None
    ) -> list[OpenQuestion]:
        """Resolve open questions and remember the conclusions they reproduce.

        Called after any knowledge write rather than inside the writes, so the
        ledger stays unaware of the question book and the two modules remain
        independently testable. A question whose stored rules reproduce the
        goal is a conclusion the layer reached on its own: it is stored as a
        ``derived`` atom with its proof snapshot, exactly like a direct
        derivation.
        """
        if sources is None:
            sources = (
                (atom.statement, atom.id)
                for atom in self.ledger.list_atoms(active_only=True, limit=10_000)
            )
        resolved = self.questions.resolve(sources)
        for question in resolved:
            if question.reproduced:
                self._remember_replayed(question)
        return resolved

    def _remember_replayed(self, question: OpenQuestion) -> str | None:
        """Store the conclusion a closed question re-derived."""
        steps = tuple(
            ReasoningStep(
                rule_id=str(step.get("rule_id") or ""),
                premises=tuple(str(item) for item in step.get("premises") or []),
                conclusion=str(step.get("conclusion") or ""),
                confidence=float(step.get("confidence") or 0.0),
                explanation=str(step.get("explanation") or ""),
            )
            for step in question.steps
        )
        if not steps:
            return None
        chain = ReasoningChain(
            goal=question.goal,
            steps=steps,
            conclusion=question.goal,
            confidence=question.confidence,
            complete=True,
        )
        return self._remember_conclusion(chain, (*question.known, *question.missing))

    def open_questions(self, *, limit: int = 20) -> list[dict[str, Any]]:
        return [item.to_dict() for item in self.questions.open(limit=limit)]

    def resolved_questions(self, *, limit: int = 20) -> list[dict[str, Any]]:
        return [item.to_dict() for item in self.questions.resolved(limit=limit)]

    def learned_rules(self, *, limit: int = 50) -> list[dict[str, Any]]:
        return [rule.to_dict() for rule in self.rule_book.list_rules(limit=limit)]

    def modality_trust(self) -> dict[str, Any]:
        """Learned per-modality trust factors, with the base reliability."""
        return {
            "stats": self.trust.stats(),
            "effective": {
                modality.value: round(self.trust.factor(modality), 4)
                for modality in Modality
            },
        }

    def knowledge(self, *, limit: int = 50) -> list[KnowledgeAtom]:
        return self.ledger.list_atoms(limit=limit)

    def consolidate(self) -> dict[str, Any]:
        """Run the buffered induction pass and fold episodes into schemas.

        Two different consolidations share the name: knowledge induction over
        buffered documents, and memory consolidation over episodes. Both are
        "sleep" work, so one call does both.
        """
        delta = AutoLearner(
            self.paths, memory=self.memory, ledger=self.ledger, rule_book=self.rule_book
        ).flush()
        memory = self.memory.consolidate()
        self._close_questions()
        return {"delta": delta, "memory": memory.to_dict()}

    def autolearn_pending(self) -> int:
        return AutoLearner(self.paths, memory=self.memory, ledger=self.ledger).pending()

    # -- reasoning --------------------------------------------------------

    def think(
        self,
        task: str,
        *,
        percepts: Iterable[Percept] = (),
        facts: Sequence[str] = (),
        rules: Sequence[Rule] = (),
        goal: str | None = None,
        use_memory: bool = True,
        use_knowledge: bool = True,
        use_causal: bool = False,
        use_derived: bool = False,
        use_learned_rules: bool = False,
        learn: bool = True,
        agent_id: str | None = None,
    ) -> CognitionResult:
        cleaned = (task or "").strip()
        context = self.ingest(percepts)
        warnings: list[str] = []
        if not context.percepts:
            warnings.append("没有可融合的感知输入")

        transfer = (
            self.transfer(cleaned) if use_memory and cleaned else TransferPlan(task=cleaned)
        )
        if use_memory and cleaned and not transfer.lessons:
            warnings.append("没有可迁移的历史经验")

        relevant = self.relevant_knowledge(cleaned) if use_knowledge else ()
        if relevant:
            # Retrieved knowledge can contradict itself: one atom derived before
            # the facts changed, one after. Citing both silently is worse than
            # saying so.
            conflicts = find_conflicts(relevant, limit=2)
            if conflicts:
                warnings.append(
                    "检索到的知识互相矛盾："
                    + "；".join(item.explain() for item in conflicts)
                )
        chain: ReasoningChain | None = None
        gaps: tuple[Gap, ...] = ()
        justification: dict[str, Any] | None = None
        derived_id: str | None = None
        # Cross-modal associations are premises too: a rule may cite
        # 「内存」同时出现在 text 与 image without the caller restating it.
        premises = tuple(dict.fromkeys([*facts, *context.facts]))
        # Learned knowledge is a premise as well, so a rule can cite what the
        # system induced from unlabeled documents. Explicit facts win on
        # conflict: the caller's statement is more specific than an induction.
        learned = tuple(atom for atom in relevant if atom.statement not in premises)
        # A conclusion the layer inferred earlier is not an observation. It is
        # only usable as a premise when the caller opts in, and it is tagged so
        # the justification can say which premises were inferred.
        observed = tuple(atom for atom in learned if atom.kind != "derived")
        inferred = (
            tuple(atom for atom in learned if atom.kind == "derived")
            if use_derived
            else ()
        )
        effective_rules = list(rules)
        if use_causal:
            effective_rules.extend(self.causal_journal.rules())
        if use_learned_rules:
            # Rules stated repeatedly in unlabeled documents are premises too;
            # they are opt-in because an induced rule is weaker than a stated one.
            effective_rules.extend(self.rule_book.rules())
        # A turn can supply what an earlier turn was missing — a stated fact or
        # a freshly retrieved atom. Close those questions before asking new ones.
        self._close_questions(
            [(statement, statement) for statement in premises]
            + [(atom.statement, atom.id) for atom in learned]
        )
        opened: list[str] = []
        if goal and (premises or observed or inferred or effective_rules):
            engine = ReasoningEngine(
                [Fact.of(statement) for statement in premises]
                + [Fact.of(atom.statement, confidence=atom.confidence) for atom in observed]
                + [
                    Fact.of(atom.statement, confidence=atom.confidence, source="derived")
                    for atom in inferred
                ],
                effective_rules,
            )
            chain = engine.query(goal)
            if chain.complete:
                # A chain says how the goal was derived; the justification says
                # which premises it cannot do without.
                justification = engine.justification(goal).to_dict()
                if learn:
                    derived_id = self._remember_conclusion(chain, premises)
            if not chain.complete:
                warnings.append("推理未得出结论")
                gaps = engine.gaps(goal)
                if gaps:
                    warnings.append("还缺前提：" + "、".join(gaps[0].missing))
                    if learn:
                        # Keep the gap instead of dropping it: the next batch of
                        # induction or the next turn can close it, and a closed
                        # question is evidence that the gap was real. The rules
                        # and known premises travel with it so the goal can be
                        # re-derived later without the caller repeating itself.
                        for gap in gaps:
                            question = self.questions.record(
                                gap.goal,
                                gap.missing,
                                known=(*premises, *(atom.statement for atom in learned)),
                                rules=effective_rules,
                            )
                            if question is not None and question.id not in opened:
                                opened.append(question.id)
            if chain.contradictions:
                # Deriving both "需要 扩容" and "不需要 扩容" is worse than
                # deriving nothing: the caller must arbitrate.
                warnings.append(
                    "推理结论自相矛盾："
                    + "；".join(
                        f"「{left}」与「{right}」" for left, right in chain.contradictions
                    )
                )

        answer, confidence = self._compose(
            task=cleaned,
            context=context,
            transfer=transfer,
            knowledge=relevant,
            chain=chain,
        )
        # Stated confidence is calibrated: a layer that keeps overpromising
        # shrinks its own confidence until its predictions match reality.
        stated = max(0.0, min(1.0, confidence * self.calibration.factor()))
        self.calibration.predict(cleaned, stated)
        return CognitionResult(
            task=cleaned,
            answer=answer,
            confidence=stated,
            context=context.to_dict(),
            memory=transfer.to_dict(),
            knowledge=tuple(atom.to_dict() for atom in relevant),
            chain=chain.to_dict() if chain is not None else None,
            warnings=tuple(warnings),
            gaps=tuple(gap.to_dict() for gap in gaps),
            justification=justification,
            derived=derived_id,
            questions=tuple(opened),
        )

    def _remember_conclusion(
        self, chain: ReasoningChain, premises: Sequence[str]
    ) -> str | None:
        """Store a confident conclusion as knowledge, with its rules as evidence.

        Reasoning that never writes anything down cannot compound: the next turn
        re-derives the same conclusion from the same facts. The atom is marked
        ``derived`` so it is never mistaken for an observation, and it decays
        like any other atom if nothing reinforces it.
        """
        if chain.confidence < DERIVE_THRESHOLD:
            return None
        statement = (chain.conclusion or "").strip()
        if not statement or statement in premises:
            return None
        atom = KnowledgeAtom(
            id=new_ulid(),
            statement=statement,
            kind="derived",
            support=1,
            confidence=chain.confidence,
            evidence=tuple(step.rule_id for step in chain.steps),
        )
        added, updated = self.ledger.assert_atoms([atom])
        ids = added or updated
        if not ids:
            return None
        # The chain is snapshotted next to the atom: a conclusion is only as
        # good as the rules that produced it, and those rules can change.
        self.ledger.save_proof(
            ids[0],
            {
                "goal": statement,
                "premises": list(premises),
                "steps": [step.to_dict() for step in chain.steps],
                "confidence": round(chain.confidence, 4),
            },
        )
        return ids[0]

    def plan(
        self,
        task: str,
        *,
        percepts: Iterable[Percept] = (),
        facts: Sequence[str] = (),
        rules: Sequence[Rule] = (),
        goal: str | None = None,
        use_memory: bool = True,
        use_knowledge: bool = True,
        use_causal: bool = False,
        use_plans: bool = True,
        use_derived: bool = False,
        use_learned_rules: bool = False,
        resume: bool = True,
        agent_id: str | None = None,
    ) -> DecisionPlan:
        """Build an ordered, evidence-backed plan for a multi-step task."""
        cleaned = (task or "").strip()
        if resume and cleaned:
            # A task that matches an unfinished plan is work to continue, not a
            # reason to rebuild the same plan from scratch.
            matches = self.plans.open_for(cleaned)
            if matches:
                stored, score = matches[0]
                return continuation(stored, score)
        context = self.ingest(percepts)
        transfer = (
            self.transfer(cleaned) if use_memory and cleaned else TransferPlan(task=cleaned)
        )
        knowledge = tuple(self.relevant_knowledge(cleaned)) if use_knowledge else ()
        template = self._plan_templates(cleaned) if use_plans and cleaned else ()
        # Known failure patterns are causal knowledge too: cite them as a step.
        risks = self.causal_journal.risks(limit=2) if use_causal else ()
        chain: ReasoningChain | None = None
        gaps: tuple[Gap, ...] = ()
        premises = tuple(dict.fromkeys([*facts, *context.facts]))
        learned = tuple(atom for atom in knowledge if atom.statement not in premises)
        observed = tuple(atom for atom in learned if atom.kind != "derived")
        inferred = (
            tuple(atom for atom in learned if atom.kind == "derived")
            if use_derived
            else ()
        )
        effective_rules = list(rules)
        if use_causal:
            effective_rules.extend(self.causal_journal.rules())
        if use_learned_rules:
            effective_rules.extend(self.rule_book.rules())
        if goal and (premises or observed or inferred or effective_rules):
            engine = ReasoningEngine(
                [Fact.of(statement) for statement in premises]
                + [Fact.of(atom.statement, confidence=atom.confidence) for atom in observed]
                + [
                    Fact.of(atom.statement, confidence=atom.confidence, source="derived")
                    for atom in inferred
                ],
                effective_rules,
            )
            chain = engine.query(goal)
            if not chain.complete:
                gaps = engine.gaps(goal)
        plan = self.planner.plan(
            cleaned,
            context=context,
            transfer=transfer,
            knowledge=knowledge,
            chain=chain,
            gaps=gaps,
            templates=template,
            risks=risks,
        )
        stated = max(0.0, min(1.0, plan.confidence * self.calibration.factor()))
        self.calibration.predict(cleaned, stated)
        return replace(plan, confidence=stated)

    def _plan_templates(self, task: str) -> tuple[PlanTemplate, ...]:
        """Procedures for each part of a composed task, in order.

        A request like 「部署 服务 并 整理 文档」 is split on its conjunction and
        each part retrieves its own finished plan, so two learned procedures can
        be chained instead of only the one that resembles the whole sentence.
        """
        parts = split_task(task) or (task,)
        templates: list[PlanTemplate] = []
        seen: set[str] = set()
        for part in parts:
            for stored, _score in self.plans.similar(part, limit=1):
                if stored.id in seen:
                    continue
                seen.add(stored.id)
                templates.append(
                    PlanTemplate(
                        id=stored.id,
                        task=stored.plan.task,
                        steps=tuple(
                            step.action
                            for step in stored.plan.steps
                            if step.id not in ("execute", "record")
                        ),
                        confidence=stored.plan.confidence,
                    )
                )
        return tuple(templates)

    def track_plan(self, plan: DecisionPlan, outcomes: Iterable[StepOutcome]) -> PlanProgress:
        """Report progress for a plan that is being executed."""
        return self.planner.track(plan, outcomes)

    def replan(
        self,
        plan: DecisionPlan,
        outcomes: Iterable[StepOutcome],
        *,
        lessons: Sequence[str] = (),
    ) -> ReplanResult:
        """Repair a plan after failed steps.

        When the caller does not supply lessons, the repair steps cite what
        similar finished tasks taught — the same transfer used by ``think`` and
        ``plan``, so a failure is repaired with experience rather than a retry.
        """
        hints = tuple(lessons) or self.transfer(plan.task, k=3).lessons
        return self.planner.replan(plan, outcomes, lessons=hints)

    # -- durable plans ----------------------------------------------------

    def save_plan(self, plan: DecisionPlan, *, plan_id: str | None = None) -> StoredPlan:
        """Persist a plan so a later turn can resume it instead of rebuilding.

        A continuation carries the id it continues, so saving it updates that
        plan rather than forking a second copy of the same work.
        """
        return self.plans.save(plan, plan_id=plan_id or plan.resumed_from or None)

    def load_plan(self, plan_id: str) -> StoredPlan | None:
        return self.plans.load(plan_id)

    def list_plans(self, *, limit: int = 20) -> list[StoredPlan]:
        return self.plans.recent(limit=limit)

    def open_plans(self, *, limit: int = 3) -> list[StoredPlan]:
        """Persisted plans that have not finished yet, newest first."""
        return [item for item in self.plans.recent(limit=50) if not item.complete][
            : max(int(limit), 1)
        ]

    def track_stored(
        self, plan_id: str, outcomes: Iterable[StepOutcome]
    ) -> tuple[StoredPlan, PlanProgress] | None:
        """Track a stored plan, persist the progress and learn from completion.

        A plan that finishes becomes an episode: the next similar task then gets
        its lessons, its success rate and its procedure, so executing a plan
        teaches the layer instead of only consuming what it already knew.
        """
        stored = self.plans.load(plan_id)
        if stored is None:
            return None
        progress = self.planner.track(stored.plan, outcomes)
        updated = self.plans.record(stored.id, progress)
        # Failed steps are causal evidence too: a step that keeps failing is a
        # pattern the next plan should avoid, not a one-off accident.
        newly_failed = set(progress.failed) - (
            set(stored.progress.failed) if stored.progress is not None else set()
        )
        if newly_failed:
            self._record_step_outcomes(stored, newly_failed, "任务失败")
            # A plan that fails teaches the next similar task too: remember the
            # failure once, with the failed steps as warnings.
            if stored.progress is None or not stored.progress.failed:
                self._remember_failed_plan(stored, progress, newly_failed)
        if updated is not None and updated.complete and not stored.complete:
            self._remember_plan(updated)
            self._record_step_outcomes(
                updated,
                {
                    step.id
                    for step in updated.plan.steps
                    if step.id not in ("execute", "record")
                },
                "任务成功",
            )
        return (updated or stored), progress

    def _record_step_outcomes(
        self, stored: StoredPlan, step_ids: Iterable[str], effect: str
    ) -> None:
        """Feed plan step outcomes into the causal journal."""
        actions = {step.id: step.action for step in stored.plan.steps}
        observations = [
            CausalObservation(
                cause=actions[step_id],
                effect=effect,
                cause_ts=float(stored.created_at),
                effect_ts=float(int(self._clock())),
            )
            for step_id in sorted(step_ids)
            if step_id in actions
        ]
        if observations:
            self.causal_journal.record(observations)

    def _remember_plan(self, stored: StoredPlan) -> Episode:
        """Write a finished plan back as an episode."""
        lessons = tuple(
            step.action
            for step in stored.plan.steps
            if step.id not in ("execute", "record")
        )
        return self.remember(
            task=stored.plan.task,
            outcome=f"计划完成：{len(stored.plan.steps)} 步全部完成",
            lessons=lessons,
            tags=("plan",),
            success=True,
        )

    def _remember_failed_plan(
        self,
        stored: StoredPlan,
        progress: PlanProgress,
        failed: Iterable[str],
    ) -> Episode:
        """Write a plan that hit failed steps back as a failed episode.

        The failed steps become warnings rather than advice: ``success=False``
        keeps them out of knowledge promotion, while ``transfer()`` still
        surfaces them for a similar task so the next attempt knows what broke.
        """
        actions = {step.id: step.action for step in stored.plan.steps}
        failed_ids = tuple(failed)
        lessons = tuple(
            f"步骤「{actions[step_id]}」失败，需先排查"
            for step_id in sorted(failed_ids)
            if step_id in actions
        )
        outcome = "计划未完成：" + (
            "；".join(progress.notes) if progress.notes else f"{len(failed_ids)} 步失败"
        )
        return self.remember(
            task=stored.plan.task,
            outcome=outcome,
            lessons=lessons,
            tags=("plan", "failed"),
            success=False,
        )

    def _compose(
        self,
        *,
        task: str,
        context: UnifiedContext,
        transfer: TransferPlan,
        knowledge: Sequence[KnowledgeAtom],
        chain: ReasoningChain | None,
    ) -> tuple[str, float]:
        if chain is not None and chain.complete:
            return (
                f"结论：{chain.conclusion}（置信度 {chain.confidence:.2f}）",
                min(context.confidence or 1.0, chain.confidence),
            )
        parts: list[str] = []
        if transfer.lessons:
            parts.append("可复用经验：" + "；".join(transfer.lessons))
        if context.text:
            parts.append("感知摘要：" + context.text.replace("\n", " / ")[:240])
        if knowledge:
            parts.append("相关知识：" + "；".join(atom.statement for atom in knowledge[:3]))
        if not parts:
            parts.append(f"没有足够信息处理任务「{task}」")
        confidence = max(
            [context.confidence, transfer.confidence]
            + [atom.confidence for atom in knowledge]
            + [0.0]
        )
        return ("\n".join(parts), confidence)

    def relevant_knowledge(self, task: str, *, limit: int = 5) -> list[KnowledgeAtom]:
        """Active atoms relevant to *task*, freshest evidence winning ties.

        Relevance is token overlap times confidence, discounted by age so an
        atom that has not been reinforced for months ranks below an equally
        relevant fresh one. The discount floors at half, so old knowledge is
        demoted rather than dropped.
        """
        tokens = tokenize(task)
        now = self._clock()
        scored: list[tuple[float, KnowledgeAtom]] = []
        for atom in self.ledger.list_atoms(limit=200):
            overlap = jaccard(tokens, tokenize(atom.statement))
            if overlap <= 0:
                continue
            stamp = atom.updated_at or atom.created_at
            if stamp <= 0:
                freshness = 1.0
            else:
                age = max(now - float(stamp), 0.0)
                freshness = KNOWLEDGE_FRESH_FLOOR + (
                    1.0 - KNOWLEDGE_FRESH_FLOOR
                ) * 0.5 ** (age / KNOWLEDGE_HALF_LIFE)
            scored.append((overlap * atom.confidence * freshness, atom))
        scored.sort(key=lambda item: item[0], reverse=True)
        return [atom for _, atom in scored[: max(int(limit), 1)]]

    def knowledge_conflicts(self, *, limit: int = 20) -> list[KnowledgeConflict]:
        """Active atoms that assert opposite things."""
        return self.ledger.conflicts(limit=limit)

    def resolve_conflicts(self, *, limit: int = 20) -> list[dict[str, Any]]:
        """Arbitrate every current conflict by evidence and report the decisions.

        The loser is deprecated, not deleted: the decision stays auditable, and
        a later induction can revive the statement if the evidence changes.
        """
        resolved: list[dict[str, Any]] = []
        for conflict in self.ledger.conflicts(limit=limit):
            winner = self.ledger.resolve(conflict)
            if winner is None:
                continue
            resolved.append(
                {
                    "kept": winner.id,
                    "kept_statement": winner.statement,
                    "dropped": conflict.loser.id,
                    "dropped_statement": conflict.loser.statement,
                    "reason": conflict.explain(),
                }
            )
        return resolved

    def verify_derived(self, atom_id: str, rules: Sequence[Rule]) -> ProofCheck:
        """Replay a derived atom's stored chain against the current rules.

        A conclusion is only as good as the rules that produced it. When a rule
        is edited or removed the atom keeps asserting something nothing derives
        any more, so the proof is replayed instead of trusted.
        """
        proof = self.ledger.proof(atom_id)
        if not proof:
            return ProofCheck(atom_id=atom_id, holds=False, detail="没有推理链快照")
        goal = str(proof.get("goal") or "").strip()
        premises = tuple(str(item) for item in proof.get("premises") or [])
        used = tuple(
            str(step.get("rule_id") or "")
            for step in proof.get("steps") or []
            if isinstance(step, dict)
        )
        available = {rule.id for rule in rules}
        missing = tuple(rule_id for rule_id in used if rule_id and rule_id not in available)
        if missing:
            return ProofCheck(
                atom_id=atom_id,
                holds=False,
                missing_rules=missing,
                detail="规则已不存在：" + "、".join(missing),
            )
        engine = ReasoningEngine([Fact.of(item) for item in premises], rules)
        chain = engine.query(goal)
        return ProofCheck(
            atom_id=atom_id,
            holds=chain.complete,
            detail=(
                "推理链仍可复现结论" if chain.complete else "当前规则无法复现该结论"
            ),
        )

    def revalidate(self, rules: Sequence[Rule]) -> dict[str, Any]:
        """Retire derived atoms whose proof no longer holds.

        Rules change; conclusions derived from them do not update themselves.
        Re-checking every derived atom keeps the ledger from asserting things
        nothing can derive any more.
        """
        checked = 0
        retired: list[dict[str, Any]] = []
        for atom in self.ledger.list_atoms(limit=10_000):
            if atom.kind != "derived":
                continue
            checked += 1
            verdict = self.verify_derived(atom.id, rules)
            if verdict.holds:
                continue
            if self.ledger.deprecate(atom.id) is not None:
                retired.append(
                    {
                        "id": atom.id,
                        "statement": atom.statement,
                        "reason": verdict.detail,
                    }
                )
        return {"checked": checked, "retired": retired}

    # -- causality --------------------------------------------------------

    def causal(
        self,
        observations: Sequence[dict[str, Any]],
        *,
        cause: str,
        query: str = "effects",
        effect: str | None = None,
        min_support: int = 2,
        max_depth: int = 4,
    ) -> dict[str, Any]:
        """Build a causal graph from observations, then answer one question.

        ``observations`` entries carry ``cause``/``effect`` and optionally
        ``cause_ts``/``effect_ts``; temporal order raises edge strength.
        ``query`` is ``effects``, ``intervene``, ``counterfactual`` or
        ``explain`` (the strongest chain ending at ``effect``).
        """
        model = CausalModel(min_support=min_support)
        for item in observations:
            if not isinstance(item, dict):
                continue
            model.observe(
                str(item.get("cause") or ""),
                str(item.get("effect") or ""),
                cause_ts=_optional_float(item.get("cause_ts")),
                effect_ts=_optional_float(item.get("effect_ts")),
            )
        edges = [edge.to_dict() for edge in model.build()]
        if query == "explain":
            target = (effect or cause or "").strip()
            path = model.explain(target, max_depth=max_depth)
            result: dict[str, Any] = {
                "effect": target,
                "path": path.to_dict() if path is not None else None,
            }
        elif query == "counterfactual":
            target = (effect or "").strip()
            detail = model.counterfactual_detail(cause, target, max_depth=max_depth)
            result = {
                # ``supported`` keeps the old reachability answer; the rest says
                # whether the cause was necessary or just one route.
                "supported": detail.reachable,
                **detail.to_dict(),
            }
        elif query == "risks":
            result = {
                "risks": [
                    {
                        "cause": edge.cause,
                        "effect": edge.effect,
                        "strength": round(edge.strength, 4),
                        "observations": edge.observations,
                    }
                    for edge in model.risks()
                ]
            }
        elif query == "intervene":
            result = model.intervene(cause, max_depth=max_depth)
        else:
            result = {
                "cause": cause,
                "effects": [
                    {"effect": name, "strength": round(strength, 4)}
                    for name, strength in model.effects_of(cause, max_depth=max_depth)
                ],
            }
        return {
            "query": query,
            "edges": edges,
            "result": result,
            "note": "强度=时序一致率×条件频率；仅在该图内成立，不代表真实因果" if edges else "观测不足，未形成因果边",
        }

    def causal_from_journal(
        self,
        *,
        cause: str,
        query: str = "effects",
        effect: str | None = None,
        min_support: int = 2,
        max_depth: int = 4,
    ) -> dict[str, Any]:
        """Answer a causal question from observations accumulated by real turns."""
        observations = self.causal_journal.as_dicts()
        if not observations:
            if query == "explain":
                empty: dict[str, Any] = {
                    "effect": (effect or cause or "").strip(),
                    "path": None,
                }
            elif query == "risks":
                empty = {"risks": []}
            elif query == "counterfactual":
                detail = CausalModel().counterfactual_detail(cause, effect or "")
                empty = {"supported": detail.reachable, **detail.to_dict()}
            else:
                empty = {"cause": cause, "effects": []}
            return {
                "query": query,
                "edges": [],
                "result": empty,
                "note": "因果日志为空：还没有足够的回合观测",
            }
        return self.causal(
            observations,
            cause=cause,
            query=query,
            effect=effect,
            min_support=min_support,
            max_depth=max_depth,
        )

    # -- evaluation -------------------------------------------------------

    def benchmark(self) -> BenchmarkReport:
        """Run the three suites on a scratch store so real memory stays clean."""
        with tempfile.TemporaryDirectory(prefix="happyclaw-cognition-") as tmp:
            scratch = PathLayout(root=Path(tmp))
            report = self.benchmark_suite.run(
                memory_factory=lambda: CognitiveMemory(scratch),
                ledger_factory=lambda: KnowledgeLedger(scratch),
                plan_factory=lambda: PlanStore(scratch),
                calibration_factory=lambda: CalibrationJournal(scratch),
            )
        save_report(self.paths, report)
        return report

    def benchmark_history(self, *, limit: int = 20) -> list[dict[str, Any]]:
        """Saved benchmark reports, newest first."""
        store = JsonStore(cognition_root(self.paths) / "benchmarks")
        return store.list_documents(".")[: max(int(limit), 1)]

    def benchmark_trend(self) -> dict[str, Any] | None:
        """Drift of the newest benchmark run against the one before it.

        ``None`` until two runs exist: a trend needs a baseline, and inventing
        one would make the gate meaningless.
        """
        history = self.benchmark_history(limit=2)
        if len(history) < 2:
            return None
        current = BenchmarkReport.from_dict(history[0])
        previous = BenchmarkReport.from_dict(history[1])
        return current.compare(previous).to_dict()

    def decay_policy(self) -> dict[str, Any]:
        """How aggressively to forget, given the latest benchmark trend.

        A regression in self-improvement means the layer is getting worse at
        acquiring knowledge, so it should hold on to what it already has for
        longer instead of forgetting on the default schedule.
        """
        trend = self.benchmark_trend()
        if trend is None:
            return {"max_unseen": 3, "reason": "还没有基准趋势，使用默认阈值"}
        if "improvement" in trend.get("regressions", []):
            return {
                "max_unseen": 5,
                "reason": "自改进效率回退：放宽遗忘阈值，先保住已有知识",
            }
        return {"max_unseen": 3, "reason": "基准稳定：按默认阈值遗忘"}

    def memory_episodes(self, *, limit: int = 50) -> list[dict[str, Any]]:
        return [episode.to_dict() for episode in self.memory.list_episodes(limit=limit)]

    def status(self) -> dict[str, Any]:
        return {
            "capabilities": self.registry.snapshot(),
            "modules_ok": self.registry.healthy(),
            "memory": self.memory.stats(),
            "knowledge": self.ledger.stats(),
            "autolearn": {"pending": self.autolearn_pending()},
            "feedback": self.feedback.summary(limit=5),
            "retired_lessons": len(self.feedback.retired()),
            "causal": self.causal_journal.stats(),
            "calibration": self.calibration.stats(),
            "questions": self.questions.stats(),
            "rules": self.rule_book.stats(),
            "modality_trust": self.trust.stats(),
            "decay_policy": self.decay_policy(),
        }


__all__ = ["CognitionResult", "CognitionService", "default_registry"]
