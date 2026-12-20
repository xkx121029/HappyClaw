"""Multi-step decision planning over the cognitive layer.

A plan is a deterministic scaffold, not free-form text: each step names the
evidence it relies on (percepts, transferred lessons, induced knowledge, a
reasoning chain), declares its dependencies, and carries a confidence. The model
can execute the steps in order and cite why each one exists.

:meth:`DecisionPlanner.track` closes the loop: given which steps finished, it
reports what is blocked, what comes next and how much of the plan's confidence
has actually been verified. :meth:`DecisionPlanner.replan` closes it further:
failed steps are replaced by explicit repair steps and every surviving step is
re-linked, so a plan can be resumed instead of restarted.
"""

from __future__ import annotations

import re
from collections.abc import Iterable, Sequence
from dataclasses import dataclass, field, replace
from typing import Any

from happyclaw.infra.cognition.knowledge import KnowledgeAtom
from happyclaw.infra.cognition.memory import TransferPlan
from happyclaw.infra.cognition.reasoning import CausalEdge, Gap, ReasoningChain
from happyclaw.infra.cognition.schema import UnifiedContext

STEP_STATUSES = frozenset({"done", "failed", "skipped"})

#: Conjunctions that join two tasks into one request. CJK separators need
#: surrounding spaces so words like 「合并」 are not split.
_TASK_SPLIT = re.compile(r"\s+(?:并|然后|接着|再|and|then)\s+|[，,;；]")


def split_task(task: str) -> tuple[str, ...]:
    """Split a composed task into its parts, keeping order and dropping empties."""
    parts = [part.strip() for part in _TASK_SPLIT.split(task or "")]
    return tuple(part for part in parts if part)


@dataclass(frozen=True)
class DecisionStep:
    id: str
    action: str
    rationale: str
    depends_on: tuple[str, ...] = ()
    confidence: float = 1.0
    evidence: tuple[str, ...] = ()

    def to_dict(self) -> dict[str, Any]:
        return {
            "id": self.id,
            "action": self.action,
            "rationale": self.rationale,
            "depends_on": list(self.depends_on),
            "confidence": round(self.confidence, 4),
            "evidence": list(self.evidence),
        }

    @classmethod
    def from_dict(cls, payload: Any) -> DecisionStep | None:
        if not isinstance(payload, dict):
            return None
        step_id = str(payload.get("id") or "").strip()
        if not step_id:
            return None
        try:
            confidence = float(payload.get("confidence", 1.0))
        except (TypeError, ValueError):
            confidence = 1.0
        return cls(
            id=step_id,
            action=str(payload.get("action") or ""),
            rationale=str(payload.get("rationale") or ""),
            depends_on=tuple(str(item) for item in payload.get("depends_on") or []),
            confidence=max(0.0, min(1.0, confidence)),
            evidence=tuple(str(item) for item in payload.get("evidence") or []),
        )


@dataclass(frozen=True)
class DecisionPlan:
    task: str
    steps: tuple[DecisionStep, ...] = ()
    confidence: float = 0.0
    warnings: tuple[str, ...] = field(default_factory=tuple)
    #: Premises the goal still needs when the reasoning chain is incomplete.
    gaps: tuple[Gap, ...] = ()
    #: Transfer summary behind the ``recall`` step (samples, success rate).
    memory: dict[str, Any] = field(default_factory=dict)
    #: Id of the open plan this one continues; empty for a fresh plan.
    resumed_from: str = ""
    #: Step ids already finished in the plan being continued.
    done: tuple[str, ...] = ()

    def to_dict(self) -> dict[str, Any]:
        return {
            "task": self.task,
            "steps": [step.to_dict() for step in self.steps],
            "confidence": round(self.confidence, 4),
            "warnings": list(self.warnings),
            "gaps": [gap.to_dict() for gap in self.gaps],
            "memory": dict(self.memory),
            "resumed_from": self.resumed_from,
            "done": list(self.done),
        }

    @classmethod
    def from_dict(cls, payload: Any) -> DecisionPlan:
        data = payload if isinstance(payload, dict) else {}
        steps = [
            step
            for step in (DecisionStep.from_dict(item) for item in data.get("steps") or [])
            if step is not None
        ]
        try:
            confidence = float(data.get("confidence", 0.0))
        except (TypeError, ValueError):
            confidence = 0.0
        gaps = tuple(
            gap
            for gap in (Gap.from_dict(item) for item in data.get("gaps") or [])
            if gap is not None
        )
        return cls(
            task=str(data.get("task") or ""),
            steps=tuple(steps),
            confidence=max(0.0, min(1.0, confidence)),
            warnings=tuple(str(item) for item in data.get("warnings") or []),
            gaps=gaps,
            memory=dict(data.get("memory") or {}),
            resumed_from=str(data.get("resumed_from") or ""),
            done=tuple(str(item) for item in data.get("done") or []),
        )


@dataclass(frozen=True)
class StepOutcome:
    """What actually happened to one planned step."""

    step_id: str
    status: str = "done"
    note: str = ""

    def to_dict(self) -> dict[str, Any]:
        return {"step_id": self.step_id, "status": self.status, "note": self.note}


@dataclass(frozen=True)
class PlanProgress:
    """Where a plan stands after some steps ran."""

    task: str
    done: tuple[str, ...] = ()
    failed: tuple[str, ...] = ()
    blocked: tuple[str, ...] = ()
    remaining: tuple[str, ...] = ()
    next_step: str | None = None
    confidence: float = 0.0
    notes: tuple[str, ...] = ()

    @property
    def complete(self) -> bool:
        return not self.remaining and not self.blocked and not self.failed

    def to_dict(self) -> dict[str, Any]:
        return {
            "task": self.task,
            "done": list(self.done),
            "failed": list(self.failed),
            "blocked": list(self.blocked),
            "remaining": list(self.remaining),
            "next_step": self.next_step,
            "confidence": round(self.confidence, 4),
            "complete": self.complete,
            "notes": list(self.notes),
        }

    @classmethod
    def from_dict(cls, payload: Any) -> PlanProgress | None:
        if not isinstance(payload, dict):
            return None
        try:
            confidence = float(payload.get("confidence", 0.0))
        except (TypeError, ValueError):
            confidence = 0.0
        next_step = payload.get("next_step")
        return cls(
            task=str(payload.get("task") or ""),
            done=tuple(str(item) for item in payload.get("done") or []),
            failed=tuple(str(item) for item in payload.get("failed") or []),
            blocked=tuple(str(item) for item in payload.get("blocked") or []),
            remaining=tuple(str(item) for item in payload.get("remaining") or []),
            next_step=str(next_step) if next_step else None,
            confidence=max(0.0, min(1.0, confidence)),
            notes=tuple(str(item) for item in payload.get("notes") or []),
        )


@dataclass(frozen=True)
class PlanTemplate:
    """A finished plan whose procedure can be reused for a similar task.

    Lessons transfer *advice*; a template transfers the *order of work* — the
    steps that actually carried a similar task to completion.
    """

    id: str
    task: str
    steps: tuple[str, ...] = ()
    confidence: float = 0.0


@dataclass(frozen=True)
class ReplanResult:
    """A repaired plan plus what changed and why."""

    plan: DecisionPlan
    reason: str
    dropped: tuple[str, ...] = ()
    added: tuple[str, ...] = ()
    kept: tuple[str, ...] = ()

    def to_dict(self) -> dict[str, Any]:
        return {
            "plan": self.plan.to_dict(),
            "reason": self.reason,
            "dropped": list(self.dropped),
            "added": list(self.added),
            "kept": list(self.kept),
        }


class DecisionPlanner:
    """Compose perception, memory, knowledge and reasoning into ordered steps."""

    def plan(
        self,
        task: str,
        *,
        context: UnifiedContext | None = None,
        transfer: TransferPlan | None = None,
        knowledge: tuple[KnowledgeAtom, ...] = (),
        chain: ReasoningChain | None = None,
        gaps: Sequence[Gap] = (),
        templates: Sequence[PlanTemplate] = (),
        risks: Sequence[CausalEdge] = (),
    ) -> DecisionPlan:
        cleaned = (task or "").strip()
        steps: list[DecisionStep] = []
        warnings: list[str] = []
        confidence = 0.5

        if context is not None and context.percepts:
            coverage = "、".join(f"{name}×{count}" for name, count in context.coverage.items())
            rationale = f"已融合 {len(context.percepts)} 个感知（{coverage}）"
            if context.conflicts:
                # Disagreement is the first thing an operator must resolve.
                rationale += "；跨模态冲突：" + "；".join(
                    conflict.detail for conflict in context.conflicts[:2]
                )
            if context.trends:
                # A moved value is a trend, not a fault: say which way it went.
                rationale += "；跨模态趋势：" + "；".join(
                    trend.detail for trend in context.trends[:2]
                )
            if context.facts:
                # Cite the associations the fuser found, so the step explains
                # *why* the modalities are treated as one observation.
                rationale += "；跨模态关联：" + "；".join(context.facts[:3])
            steps.append(
                DecisionStep(
                    id="perceive",
                    action="核对多模态输入",
                    rationale=rationale,
                    confidence=context.confidence,
                    evidence=tuple(item.id for item in context.percepts),
                )
            )
            confidence += 0.1

        if transfer is not None and transfer.lessons:
            rationale = "；".join(transfer.lessons)
            if transfer.samples:
                rationale = (
                    f"历史同类任务 {transfer.samples} 次，成功率 "
                    f"{transfer.success_rate:.0%}；" + rationale
                )
            steps.append(
                DecisionStep(
                    id="recall",
                    action="复用历史经验",
                    rationale=rationale,
                    confidence=transfer.confidence,
                    evidence=transfer.sources,
                )
            )
            # Outcome evidence, not just similarity: lessons from tasks that
            # usually failed should not raise confidence as much.
            confidence += 0.15 * (transfer.success_rate if transfer.samples else 1.0)
            if transfer.samples and transfer.success_rate < 0.5:
                warnings.append(
                    f"同类任务历史成功率仅 {transfer.success_rate:.0%}"
                    f"（{transfer.samples} 次），执行前先确认前提"
                )

        if knowledge:
            steps.append(
                DecisionStep(
                    id="ground",
                    action="用归纳知识约束执行",
                    rationale="；".join(atom.statement for atom in knowledge[:3]),
                    confidence=max(atom.confidence for atom in knowledge),
                    evidence=tuple(atom.id for atom in knowledge),
                )
            )
            confidence += 0.1

        emitted = 0
        for template in templates:
            if not template.steps:
                continue
            # Procedure transfer: the order of work that finished a similar
            # task, not just advice about it. A composed task gets one step per
            # part, so two learned procedures can be chained.
            steps.append(
                DecisionStep(
                    id="reuse" if emitted == 0 else f"reuse-{emitted + 1}",
                    action=f"复用已完成计划：{template.task}",
                    rationale="上次同类任务按「"
                    + " → ".join(template.steps[:4])
                    + "」完成；本次沿用该顺序，按差异调整",
                    confidence=min(0.9, template.confidence),
                    evidence=(template.id,),
                )
            )
            confidence += 0.1 if emitted == 0 else 0.05
            emitted += 1

        if risks:
            # Failure patterns learned from finished turns: the plan must say
            # what to avoid before it says what to do.
            cited = tuple(risks[:2])
            steps.append(
                DecisionStep(
                    id="risk",
                    action="避开已知失败模式",
                    rationale="；".join(
                        f"「{edge.cause}」之后任务失败"
                        f"（强度 {edge.strength:.2f}，{edge.observations} 次观测）"
                        for edge in cited
                    )
                    + "；执行前先确认这些前提",
                    confidence=min(0.9, max(edge.strength for edge in cited)),
                    evidence=tuple(f"{edge.cause}→{edge.effect}" for edge in cited),
                )
            )
            confidence += 0.05

        if chain is not None:
            if chain.contradictions:
                warnings.append(
                    "推理结论自相矛盾："
                    + "；".join(
                        f"「{left}」与「{right}」" for left, right in chain.contradictions
                    )
                )
            if chain.complete:
                steps.append(
                    DecisionStep(
                        id="verify",
                        action=f"验证推理链：{chain.goal}",
                        rationale=chain.explain(),
                        confidence=chain.confidence,
                        evidence=tuple(step.rule_id for step in chain.steps),
                    )
                )
                confidence = max(confidence, chain.confidence)
            else:
                warnings.append(f"推理未能证明「{chain.goal}」，执行前需补充事实或规则")
                if gaps:
                    # The engine ran the rules backwards: turn "cannot prove it"
                    # into a concrete step that names the missing premises.
                    steps.append(
                        DecisionStep(
                            id="verify",
                            action=f"补齐推理前提：{chain.goal}",
                            rationale="；".join(gap.explain() for gap in gaps[:2]),
                            confidence=0.4,
                            evidence=tuple(gap.rule_id for gap in gaps),
                        )
                    )

        depends = tuple(step.id for step in steps)
        steps.append(
            DecisionStep(
                id="execute",
                action=f"执行任务：{cleaned}",
                rationale="按上述证据与约束执行；遇到冲突时以推理链和知识为准",
                depends_on=depends,
                confidence=min(0.95, confidence),
            )
        )
        steps.append(
            DecisionStep(
                id="record",
                action="记录结果与可迁移经验",
                rationale="任务结束后写入 episode，供后续同类任务迁移",
                depends_on=("execute",),
                confidence=0.9,
            )
        )
        return DecisionPlan(
            task=cleaned,
            steps=tuple(steps),
            confidence=min(0.95, confidence),
            warnings=tuple(warnings),
            gaps=tuple(gaps) if chain is not None and not chain.complete else (),
            # The recall step cites the success rate; expose the same numbers so
            # a caller can audit the confidence instead of trusting the prose.
            memory=transfer.to_dict() if transfer is not None else {},
        )

    def track(self, plan: DecisionPlan, outcomes: Iterable[StepOutcome]) -> PlanProgress:
        """Report what is done, blocked and next for a plan being executed."""
        status = {
            outcome.step_id: outcome.status
            for outcome in outcomes
            if outcome.step_id and outcome.status in STEP_STATUSES
        }
        done: list[str] = []
        failed: list[str] = []
        blocked: list[str] = []
        remaining: list[str] = []
        notes: list[str] = []
        for step in plan.steps:
            state = status.get(step.id)
            if state == "done":
                done.append(step.id)
                continue
            if state == "failed":
                failed.append(step.id)
                continue
            if state == "skipped":
                continue
            # Dependencies always precede their dependants in plan order.
            missing = [dep for dep in step.depends_on if dep not in done]
            if missing:
                blocked.append(step.id)
                notes.append(f"步骤 {step.id} 被 {', '.join(missing)} 阻塞")
                continue
            remaining.append(step.id)
        total = len(plan.steps)
        verified = sum(step.confidence for step in plan.steps if step.id in done)
        return PlanProgress(
            task=plan.task,
            done=tuple(done),
            failed=tuple(failed),
            blocked=tuple(blocked),
            remaining=tuple(remaining),
            next_step=remaining[0] if remaining else None,
            confidence=(verified / total) if total else 0.0,
            notes=tuple(notes),
        )

    def replan(
        self,
        plan: DecisionPlan,
        outcomes: Iterable[StepOutcome],
        *,
        lessons: Sequence[str] = (),
    ) -> ReplanResult:
        """Repair a plan after some of its steps failed.

        Completed and skipped steps are dropped (their effect is already
        realised), each failed step is replaced by a ``recover-<id>`` step that
        cites the failure note and any transferable lessons, and every surviving
        step is re-linked so it depends on the repair instead of the failure.
        The result is a plan that resumes from where execution stopped.
        """
        items = list(outcomes)
        progress = self.track(plan, items)
        if not plan.steps:
            return ReplanResult(plan=plan, reason="计划为空，无需重规划")
        if not progress.failed:
            return ReplanResult(
                plan=plan,
                reason="没有失败步骤，按原计划继续",
                kept=tuple(
                    step.id
                    for step in plan.steps
                    if step.id in set(progress.remaining) | set(progress.blocked)
                ),
            )
        notes = {item.step_id: item.note.strip() for item in items if item.note.strip()}
        failed = set(progress.failed)
        accounted = (
            set(progress.done) | failed | set(progress.blocked) | set(progress.remaining)
        )
        # A skipped step was deliberately abandoned, so it counts as satisfied:
        # keeping it as a dependency would leave the new plan permanently blocked.
        satisfied = set(progress.done) | {
            step.id for step in plan.steps if step.id not in accounted
        }
        repair = {step_id: f"recover-{step_id}" for step_id in failed}
        hint = "；参考经验：" + "；".join(lessons[:3]) if lessons else ""

        def relink(depends_on: tuple[str, ...]) -> tuple[str, ...]:
            return tuple(repair.get(dep, dep) for dep in depends_on if dep not in satisfied)

        steps: list[DecisionStep] = []
        dropped: list[str] = []
        added: list[str] = []
        kept: list[str] = []
        for step in plan.steps:
            if step.id in failed:
                note = notes.get(step.id, "")
                reason = f"步骤 {step.id} 未成功" + (f"：{note}" if note else "")
                steps.append(
                    DecisionStep(
                        id=repair[step.id],
                        action=f"修复失败步骤：{step.action}",
                        rationale=reason + "；先定位原因再重试" + hint,
                        depends_on=relink(step.depends_on),
                        confidence=0.5,
                        evidence=step.evidence,
                    )
                )
                added.append(repair[step.id])
                continue
            if step.id in satisfied:
                dropped.append(step.id)
                continue
            steps.append(replace(step, depends_on=relink(step.depends_on)))
            kept.append(step.id)
        warnings = tuple(plan.warnings) + (
            f"已重规划：{len(failed)} 个步骤失败，插入 {len(added)} 个修复步骤",
        )
        return ReplanResult(
            plan=DecisionPlan(
                task=plan.task,
                steps=tuple(steps),
                confidence=plan.confidence,
                warnings=warnings,
                gaps=plan.gaps,
            ),
            reason=f"{len(failed)} 个步骤失败，已插入修复步骤并重连依赖",
            dropped=tuple(dropped),
            added=tuple(added),
            kept=tuple(kept),
        )


__all__ = [
    "DecisionPlan",
    "DecisionPlanner",
    "DecisionStep",
    "PlanProgress",
    "ReplanResult",
    "STEP_STATUSES",
    "StepOutcome",
]
