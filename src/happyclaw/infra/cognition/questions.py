"""Open questions: what the layer could not prove, kept until it can.

The reasoner already reports which premises are missing when a goal is
underivable. Forgetting that between turns means the same gap is rediscovered
from scratch every time, and induction has no way of knowing which of its new
atoms actually closed something. Each gap is therefore recorded as an open
question — goal plus the premises one rule route still needs — and every later
turn that supplies a premise (a stated fact, an induced atom, a promoted
lesson) resolves the questions it covers.

Matching is textual containment over normalized statements, so a rule premise
（``部署 失败``）is covered by a knowledge atom that states it inside a longer
sentence. Deterministic on purpose: the book must not need a model to decide
what it already knows.
"""

from __future__ import annotations

import time
from collections.abc import Callable, Iterable, Sequence
from dataclasses import dataclass
from typing import Any

from happyclaw.infra.cognition.knowledge import _statement_key
from happyclaw.infra.cognition.paths import cognition_root
from happyclaw.infra.cognition.reasoning import Fact, ReasoningEngine, Rule
from happyclaw.infra.evolution.storage import JsonStore
from happyclaw.infra.utils.paths import PathLayout
from happyclaw.infra.utils.ulid import new_ulid

OPEN = "open"
RESOLVED = "resolved"
QUESTION_STATUSES = frozenset({OPEN, RESOLVED})

#: Keep the book bounded; resolved questions are pruned before open ones.
MAX_QUESTIONS = 200


def _clean(statement: str) -> str:
    """Normalize a statement for containment tests.

    Induced atoms wrap their pattern in 「」, which is presentation, not
    meaning; strip it before comparing so ``「内存 扩容」…`` covers the premise
    ``内存 扩容``.
    """
    text = (statement or "").strip()
    for mark in ("「", "」", "“", "”", '"'):
        text = text.replace(mark, "")
    return _statement_key(text)


def _covers(statement: str, premise: str) -> bool:
    text = _clean(statement)
    need = _clean(premise)
    return bool(text and need and need in text)


@dataclass(frozen=True)
class OpenQuestion:
    """A goal the layer wanted to derive plus the premises still missing."""

    id: str
    goal: str
    missing: tuple[str, ...]
    created_at: int = 0
    asked: int = 1
    status: str = OPEN
    resolved_at: int = 0
    #: Ids of the facts/atoms that supplied the missing premises.
    resolved_by: tuple[str, ...] = ()
    #: Premises already known when the gap was recorded.
    known: tuple[str, ...] = ()
    #: ``(rule_id, premises, conclusion, confidence)`` given at that time, so
    #: the goal can be re-derived once the missing premises arrive.
    rules: tuple[tuple[str, tuple[str, ...], str, float], ...] = ()
    #: Whether those rules reproduce the goal after the gap is filled.
    reproduced: bool = False
    #: Confidence of that replay; 0.0 when it does not reproduce.
    confidence: float = 0.0
    #: Steps of the replay chain, so a reproduced conclusion can be stored
    #: with the same proof snapshot a direct derivation gets.
    steps: tuple[dict[str, Any], ...] = ()

    @property
    def resolved(self) -> bool:
        return self.status == RESOLVED

    def explain(self) -> str:
        premises = "、".join(f"「{item}」" for item in self.missing)
        if self.resolved:
            sources = "、".join(self.resolved_by) or "新的已知前提"
            if self.reproduced:
                return (
                    f"「{self.goal}」缺的前提{premises}已由 {sources} 补齐，"
                    f"并据此重新推出结论（置信度 {self.confidence:.2f}）。"
                )
            return f"「{self.goal}」缺的前提{premises}已由 {sources} 补齐，但给定规则仍无法复现该结论。"
        return f"「{self.goal}」还缺前提{premises}（已追问 {self.asked} 次）。"

    def replay(
        self, premises: Sequence[str]
    ) -> tuple[bool, float, tuple[dict[str, Any], ...]]:
        """Re-run the stored rules against known + newly filled premises."""
        if not self.rules:
            return False, 0.0, ()
        rules = tuple(
            Rule.of(rule_id, items, conclusion, confidence)
            for rule_id, items, conclusion, confidence in self.rules
        )
        engine = ReasoningEngine(
            [Fact.of(statement) for statement in (*self.known, *premises)],
            rules,
        )
        chain = engine.query(self.goal)
        steps = tuple(step.to_dict() for step in chain.steps)
        return chain.complete, round(chain.confidence, 4), steps

    def to_dict(self) -> dict[str, Any]:
        return {
            "id": self.id,
            "goal": self.goal,
            "missing": list(self.missing),
            "created_at": self.created_at,
            "asked": self.asked,
            "status": self.status,
            "resolved_at": self.resolved_at,
            "resolved_by": list(self.resolved_by),
            "known": list(self.known),
            "rules": [list(rule) for rule in self.rules],
            "reproduced": self.reproduced,
            "confidence": round(self.confidence, 4),
            "steps": [dict(step) for step in self.steps],
            "explanation": self.explain(),
        }

    @classmethod
    def from_dict(cls, payload: Any) -> OpenQuestion | None:
        if not isinstance(payload, dict):
            return None
        goal = str(payload.get("goal") or "").strip()
        missing = tuple(
            str(item).strip() for item in payload.get("missing") or [] if str(item).strip()
        )
        if not goal or not missing:
            return None
        status = str(payload.get("status") or OPEN)
        rules: list[tuple[str, tuple[str, ...], str, float]] = []
        for item in payload.get("rules") or []:
            if not isinstance(item, (list, tuple)) or len(item) != 4:
                continue
            rule_id, items, conclusion, confidence = item
            rules.append(
                (
                    str(rule_id),
                    tuple(str(premise) for premise in items or ()),
                    str(conclusion),
                    float(confidence or 0.0),
                )
            )
        return cls(
            id=str(payload.get("id") or ""),
            goal=goal,
            missing=missing,
            created_at=int(payload.get("created_at") or 0),
            asked=max(int(payload.get("asked") or 1), 1),
            status=status if status in QUESTION_STATUSES else OPEN,
            resolved_at=int(payload.get("resolved_at") or 0),
            resolved_by=tuple(
                str(item) for item in payload.get("resolved_by") or [] if str(item)
            ),
            known=tuple(
                str(item) for item in payload.get("known") or [] if str(item).strip()
            ),
            rules=tuple(rules),
            reproduced=bool(payload.get("reproduced")),
            confidence=max(0.0, min(1.0, float(payload.get("confidence") or 0.0))),
            steps=tuple(
                dict(step)
                for step in payload.get("steps") or []
                if isinstance(step, dict)
            ),
        )


class QuestionBook:
    """Persist gaps and close them when knowledge catches up."""

    def __init__(self, paths: PathLayout, *, clock: Callable[[], float] = time.time) -> None:
        self._store = JsonStore(cognition_root(paths) / "questions")
        self._clock = clock

    # -- storage ----------------------------------------------------------

    def _raw(self) -> list[OpenQuestion]:
        payload = self._store.read("questions.json", [])
        if not isinstance(payload, list):
            return []
        return [
            question
            for question in (OpenQuestion.from_dict(item) for item in payload)
            if question is not None
        ]

    def _write(self, records: Sequence[OpenQuestion]) -> None:
        kept = list(records)
        if len(kept) > MAX_QUESTIONS:
            # Resolved questions are history; open ones are still work to do.
            resolved = [item for item in kept if item.resolved]
            drop = len(kept) - MAX_QUESTIONS
            doomed = {item.id for item in resolved[:drop]}
            kept = [
                item
                for item in kept
                if item.id not in doomed
            ][-MAX_QUESTIONS:]
        self._store.write("questions.json", [item.to_dict() for item in kept])

    # -- recording --------------------------------------------------------

    def record(
        self,
        goal: str,
        missing: Iterable[str],
        *,
        known: Iterable[str] = (),
        rules: Sequence[Rule] = (),
    ) -> OpenQuestion | None:
        """Open a question for a goal, or count a repeat of the same one.

        Re-asking the same goal with the same premises must not create a
        second entry: the book is a set of gaps, and ``asked`` is its evidence
        that the gap persists. ``known`` and ``rules`` are stored so the goal
        can be re-derived later without the caller repeating itself.
        """
        cleaned = (goal or "").strip()
        premises = tuple(
            dict.fromkeys(_statement_key(item) for item in missing if (item or "").strip())
        )
        if not cleaned or not premises:
            return None
        snapshot = tuple(
            (rule.id, rule.premises, rule.conclusion, rule.confidence) for rule in rules
        )
        context = tuple(dict.fromkeys(item.strip() for item in known if (item or "").strip()))
        records = self._raw()
        for index, record in enumerate(records):
            if record.resolved or record.goal != cleaned:
                continue
            if set(record.missing) != set(premises):
                continue
            repeated = OpenQuestion(
                id=record.id,
                goal=record.goal,
                missing=record.missing,
                created_at=record.created_at,
                asked=record.asked + 1,
                # The newest turn has the fresher context: a rule edited in
                # between must be the one used for the later replay.
                known=context or record.known,
                rules=snapshot or record.rules,
            )
            records[index] = repeated
            self._write(records)
            return repeated
        question = OpenQuestion(
            id=new_ulid(),
            goal=cleaned,
            missing=premises,
            created_at=int(self._clock()),
            known=context,
            rules=snapshot,
        )
        records.append(question)
        self._write(records)
        return question

    def resolve(
        self, sources: Iterable[tuple[str, str]]
    ) -> list[OpenQuestion]:
        """Close every open question whose missing premises are now all stated.

        ``sources`` pairs a statement with the id (or text) that carries it, so
        the answer records *what* filled the gap rather than only that it is
        gone. The stored rules are then replayed: a covered gap is not the same
        thing as a derivable goal, and the question says which one happened.
        """
        available = [(statement, label) for statement, label in sources if statement]
        records = self._raw()
        resolved: list[OpenQuestion] = []
        for index, record in enumerate(records):
            if record.resolved:
                continue
            filled: list[str] = []
            for premise in record.missing:
                match = next(
                    (
                        label
                        for statement, label in available
                        if _covers(statement, premise)
                    ),
                    None,
                )
                if match is None:
                    break
                if match not in filled:
                    filled.append(match)
            else:
                reproduced, confidence, steps = record.replay(record.missing)
                closed = OpenQuestion(
                    id=record.id,
                    goal=record.goal,
                    missing=record.missing,
                    created_at=record.created_at,
                    asked=record.asked,
                    status=RESOLVED,
                    resolved_at=int(self._clock()),
                    resolved_by=tuple(filled),
                    known=record.known,
                    rules=record.rules,
                    reproduced=reproduced,
                    confidence=confidence,
                    steps=steps,
                )
                records[index] = closed
                resolved.append(closed)
        if resolved:
            self._write(records)
        return resolved

    # -- reading ----------------------------------------------------------

    def list_questions(
        self, *, status: str | None = None, limit: int = 50
    ) -> list[OpenQuestion]:
        records = self._raw()
        if status:
            records = [item for item in records if item.status == status]
        return records[-max(int(limit), 1) :]

    def open(self, *, limit: int = 50) -> list[OpenQuestion]:
        return self.list_questions(status=OPEN, limit=limit)

    def resolved(self, *, limit: int = 50) -> list[OpenQuestion]:
        return self.list_questions(status=RESOLVED, limit=limit)

    def stats(self) -> dict[str, Any]:
        records = self._raw()
        open_count = sum(1 for item in records if not item.resolved)
        return {
            "open": open_count,
            "resolved": len(records) - open_count,
            "total": len(records),
            "reason": (
                f"还有 {open_count} 个缺口等待前提" if open_count else "没有未解决的推理缺口"
            ),
        }


__all__ = [
    "MAX_QUESTIONS",
    "OPEN",
    "RESOLVED",
    "OpenQuestion",
    "QuestionBook",
]
