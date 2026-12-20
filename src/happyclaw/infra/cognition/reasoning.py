"""Explainable rule reasoning and causal modelling.

Two engines live here:

* :class:`ReasoningEngine` performs forward chaining over explicit facts and
  rules. Every derived fact keeps the rule and premises that produced it, so a
  conclusion always comes with a replayable chain instead of a similarity score.
  When a goal cannot be derived, :meth:`ReasoningEngine.gaps` runs the same
  rules backwards and reports which premises are missing — the engine can ask
  for what it needs instead of only failing.
* :class:`CausalModel` turns repeated, time-ordered observations into weighted
  cause→effect edges and answers intervention / counterfactual questions.

Both are deterministic and dependency-free, which makes them testable and keeps
the LLM as an optional narrator rather than the source of truth.
"""

from __future__ import annotations

import time
from collections import defaultdict
from collections.abc import Iterable, Sequence
from dataclasses import dataclass
from typing import Any


def _key(text: str) -> str:
    return " ".join((text or "").lower().split())


#: Markers that flip a statement's meaning. Chinese markers attach to the first
#: token ("需要" → "不需要"); English ones are separate leading words.
_NEGATION_PREFIXES = ("不", "非", "无", "未", "没", "别", "勿")
_NEGATION_WORDS = ("not", "no")
#: Standalone negation tokens that can sit anywhere in a statement, so
#: 「写入 不会 失败」 contradicts 「写入 失败」 just like a leading 「不」 does.
_NEGATION_TOKENS = frozenset(
    {"不", "未", "没", "没有", "不会", "不能", "无法", "并非", "not", "no"}
)


def _negations(statement: str) -> set[str]:
    """Statements that would contradict *statement*."""
    key = _key(statement)
    if not key:
        return set()
    out: set[str] = set()
    for word in _NEGATION_WORDS:
        if key.startswith(f"{word} "):
            out.add(key[len(word) + 1 :])
        else:
            out.add(f"{word} {key}")
    head, _, tail = key.partition(" ")
    for prefix in _NEGATION_PREFIXES:
        if head.startswith(prefix) and len(head) > len(prefix):
            out.add(" ".join(part for part in (head[len(prefix) :], tail) if part))
        else:
            out.add(" ".join(part for part in (prefix + head, tail) if part))
    # Mid-sentence negation: a standalone marker is dropped, and a prefixed
    # token is stripped, so the positive form is recognised wherever it sits.
    tokens = key.split(" ")
    for index, token in enumerate(tokens):
        if token in _NEGATION_TOKENS:
            rest = tokens[:index] + tokens[index + 1 :]
            if rest:
                out.add(" ".join(rest))
            continue
        for prefix in _NEGATION_PREFIXES:
            if token.startswith(prefix) and len(token) > len(prefix):
                rest = [*tokens[:index], token[len(prefix) :], *tokens[index + 1 :]]
                out.add(" ".join(rest))
    out.discard(key)
    return out


#: Effects that mean a turn went wrong. ``CausalModel.risks`` reports what has
#: repeatedly preceded them, which is the actionable side of the graph.
FAILURE_EFFECTS = frozenset({"任务失败"})


@dataclass(frozen=True)
class Fact:
    key: str
    statement: str
    confidence: float = 1.0
    source: str = "input"

    @classmethod
    def of(cls, statement: str, *, confidence: float = 1.0, source: str = "input") -> Fact:
        return cls(
            key=_key(statement),
            statement=(statement or "").strip(),
            confidence=max(0.0, min(1.0, confidence)),
            source=source,
        )

    def to_dict(self) -> dict[str, Any]:
        return {
            "key": self.key,
            "statement": self.statement,
            "confidence": round(self.confidence, 4),
            "source": self.source,
        }


@dataclass(frozen=True)
class Rule:
    id: str
    premises: tuple[str, ...]
    conclusion: str
    confidence: float = 1.0
    explanation: str = ""

    @classmethod
    def of(
        cls,
        rule_id: str,
        premises: Sequence[str],
        conclusion: str,
        confidence: float = 1.0,
        explanation: str = "",
    ) -> Rule:
        return cls(
            id=rule_id,
            premises=tuple(_key(item) for item in premises),
            conclusion=_key(conclusion),
            confidence=max(0.0, min(1.0, confidence)),
            explanation=explanation,
        )

    def to_dict(self) -> dict[str, Any]:
        return {
            "id": self.id,
            "premises": list(self.premises),
            "conclusion": self.conclusion,
            "confidence": round(self.confidence, 4),
            "explanation": self.explanation,
        }


@dataclass(frozen=True)
class ReasoningStep:
    rule_id: str
    premises: tuple[str, ...]
    conclusion: str
    confidence: float
    explanation: str = ""

    def to_dict(self) -> dict[str, Any]:
        return {
            "rule_id": self.rule_id,
            "premises": list(self.premises),
            "conclusion": self.conclusion,
            "confidence": round(self.confidence, 4),
            "explanation": self.explanation,
        }


@dataclass(frozen=True)
class ReasoningChain:
    goal: str
    steps: tuple[ReasoningStep, ...] = ()
    conclusion: str = ""
    confidence: float = 0.0
    complete: bool = False
    #: Pairs of facts that negate each other. A rule base can be locally
    #: consistent and still derive both "需要 扩容" and "不需要 扩容".
    contradictions: tuple[tuple[str, str], ...] = ()

    def explain(self) -> str:
        if not self.steps:
            lines = [f"「{self.goal}」是已知事实（置信度 {self.confidence:.2f}）。"]
        else:
            lines = []
            for index, step in enumerate(self.steps, start=1):
                premises = "、".join(f"「{item}」" for item in step.premises)
                reason = f"（{step.explanation}）" if step.explanation else ""
                lines.append(
                    f"{index}. 因为 {premises}，由规则 {step.rule_id}{reason} 推出"
                    f"「{step.conclusion}」，置信度 {step.confidence:.2f}。"
                )
        if self.contradictions:
            pairs = "；".join(f"「{left}」与「{right}」" for left, right in self.contradictions)
            lines.append(f"注意：结论自相矛盾——{pairs}，需要人工裁决。")
        return "\n".join(lines)

    def to_dict(self) -> dict[str, Any]:
        return {
            "goal": self.goal,
            "steps": [step.to_dict() for step in self.steps],
            "conclusion": self.conclusion,
            "confidence": round(self.confidence, 4),
            "complete": self.complete,
            "contradictions": [list(pair) for pair in self.contradictions],
            "explanation": self.explain(),
        }


@dataclass(frozen=True)
class Justification:
    """Which premises the conclusion actually depends on.

    A chain lists every premise it touched; a justification separates the ones
    the conclusion cannot survive without from the ones that were merely
    available. The test is counterfactual: drop the premise, re-derive, and see
    whether another route still reaches the goal.
    """

    goal: str
    complete: bool = False
    #: Premises whose removal makes the goal underivable.
    necessary: tuple[str, ...] = ()
    #: Premises the chain used but does not depend on (another route exists).
    redundant: tuple[str, ...] = ()
    #: Premises that were themselves inferred earlier, not observed.
    derived: tuple[str, ...] = ()
    #: True when the goal is an input fact, so nothing was inferred.
    given: bool = False

    def explain(self) -> str:
        if not self.complete:
            return f"「{self.goal}」无法推出，没有可解释的依赖。"
        if self.given:
            if self.derived:
                return f"「{self.goal}」是此前推出的结论，不是直接观测。"
            return f"「{self.goal}」是已知事实，不依赖任何推理前提。"
        parts: list[str] = []
        if self.necessary:
            parts.append("必要前提：" + "、".join(f"「{item}」" for item in self.necessary))
        if self.redundant:
            parts.append("可省略前提：" + "、".join(f"「{item}」" for item in self.redundant))
        if self.derived:
            parts.append("其中推断前提：" + "、".join(f"「{item}」" for item in self.derived))
        if not parts:
            return f"「{self.goal}」的结论不依赖任何输入前提。"
        return f"「{self.goal}」的" + "；".join(parts) + "。"

    def to_dict(self) -> dict[str, Any]:
        return {
            "goal": self.goal,
            "complete": self.complete,
            "necessary": list(self.necessary),
            "redundant": list(self.redundant),
            "derived": list(self.derived),
            "given": self.given,
            "explanation": self.explain(),
        }


@dataclass(frozen=True)
class Gap:
    """What is still missing before ``goal`` can be derived.

    One gap is one rule that concludes the goal plus the premises that rule
    needs but the fact base does not establish. ``deeper`` explains why a
    missing premise is itself unavailable, so a caller can see the whole
    requirement tree instead of a flat "cannot prove it".
    """

    goal: str
    missing: tuple[str, ...]
    rule_id: str
    confidence: float
    deeper: tuple[Gap, ...] = ()

    def explain(self) -> str:
        premises = "、".join(f"「{item}」" for item in self.missing)
        text = (
            f"要推出「{self.goal}」，规则 {self.rule_id} 还缺前提 {premises}"
            f"（置信度上限 {self.confidence:.2f}）"
        )
        if self.deeper:
            text += "；其中 " + "；".join(gap.explain() for gap in self.deeper)
        return text + "。"

    def to_dict(self) -> dict[str, Any]:
        return {
            "goal": self.goal,
            "missing": list(self.missing),
            "rule_id": self.rule_id,
            "confidence": round(self.confidence, 4),
            "deeper": [gap.to_dict() for gap in self.deeper],
            "explanation": self.explain(),
        }

    @classmethod
    def from_dict(cls, payload: Any) -> Gap | None:
        if not isinstance(payload, dict):
            return None
        goal = str(payload.get("goal") or "").strip()
        missing = tuple(str(item) for item in payload.get("missing") or [] if str(item).strip())
        if not goal or not missing:
            return None
        try:
            confidence = float(payload.get("confidence", 0.0))
        except (TypeError, ValueError):
            confidence = 0.0
        deeper = tuple(
            gap
            for gap in (cls.from_dict(item) for item in payload.get("deeper") or [])
            if gap is not None
        )
        return cls(
            goal=goal,
            missing=missing,
            rule_id=str(payload.get("rule_id") or ""),
            confidence=max(0.0, min(1.0, confidence)),
            deeper=deeper,
        )


class ReasoningEngine:
    """Forward-chaining inference with provenance for every conclusion."""

    def __init__(
        self,
        facts: Iterable[Fact] = (),
        rules: Iterable[Rule] = (),
        *,
        max_depth: int = 8,
    ) -> None:
        self._facts: dict[str, Fact] = {}
        for fact in facts:
            self._facts[fact.key] = fact
        self._rules = list(rules)
        self._max_depth = max(int(max_depth), 1)

    def add_fact(self, fact: Fact) -> None:
        self._facts[fact.key] = fact

    def add_rule(self, rule: Rule) -> None:
        self._rules.append(rule)

    def _closure(self) -> tuple[dict[str, Fact], dict[str, ReasoningStep]]:
        facts = dict(self._facts)
        derived: dict[str, ReasoningStep] = {}
        fired: set[str] = set()
        for _ in range(self._max_depth):
            progressed = False
            for rule in self._rules:
                if rule.id in fired:
                    continue
                if any(premise not in facts for premise in rule.premises):
                    continue
                confidence = min(facts[premise].confidence for premise in rule.premises)
                confidence *= rule.confidence
                fired.add(rule.id)
                if rule.conclusion in facts and facts[rule.conclusion].confidence >= confidence:
                    continue
                facts[rule.conclusion] = Fact(
                    key=rule.conclusion,
                    statement=rule.conclusion,
                    confidence=confidence,
                    source=f"rule:{rule.id}",
                )
                derived[rule.conclusion] = ReasoningStep(
                    rule_id=rule.id,
                    premises=rule.premises,
                    conclusion=rule.conclusion,
                    confidence=confidence,
                    explanation=rule.explanation,
                )
                progressed = True
            if not progressed:
                break
        return facts, derived

    def derive_all(self) -> list[Fact]:
        facts, _ = self._closure()
        return [fact for key, fact in facts.items() if key not in self._facts]

    def contradictions(self) -> tuple[tuple[str, str], ...]:
        """Pairs of facts in the closure that negate each other."""
        facts, _ = self._closure()
        return self._contradictions(facts)

    @staticmethod
    def _contradictions(facts: dict[str, Fact]) -> tuple[tuple[str, str], ...]:
        keys = set(facts)
        pairs: list[tuple[str, str]] = []
        seen: set[tuple[str, str]] = set()
        for key in sorted(keys):
            for other in _negations(key):
                if other not in keys:
                    continue
                pair = (key, other) if key < other else (other, key)
                if pair in seen:
                    continue
                seen.add(pair)
                pairs.append(pair)
        return tuple(pairs)

    def query(self, goal: str) -> ReasoningChain:
        key = _key(goal)
        facts, derived = self._closure()
        contradictions = self._contradictions(facts)
        fact = facts.get(key)
        if fact is None:
            return ReasoningChain(
                goal=(goal or "").strip(),
                complete=False,
                contradictions=contradictions,
            )
        steps = self._trace(key, derived, seen=set())
        return ReasoningChain(
            goal=(goal or "").strip(),
            steps=tuple(steps),
            conclusion=fact.statement,
            confidence=fact.confidence,
            complete=True,
            contradictions=contradictions,
        )

    def _trace(
        self,
        key: str,
        derived: dict[str, ReasoningStep],
        *,
        seen: set[str],
    ) -> list[ReasoningStep]:
        if key in seen or key not in derived:
            return []
        seen.add(key)
        step = derived[key]
        steps: list[ReasoningStep] = []
        for premise in step.premises:
            steps.extend(self._trace(premise, derived, seen=seen))
        steps.append(step)
        return steps

    def justification(self, goal: str) -> Justification:
        """Which input premises the goal really depends on.

        The chain answers "how was this derived"; this answers "what would
        break it". Every input premise the chain touched is removed in turn and
        the goal is re-derived: if another route still reaches it, the premise
        was redundant, otherwise it was necessary. That distinction is what
        keeps an explanation from being a list of everything that happened to
        be true.
        """
        key = _key(goal)
        if not key:
            return Justification(goal=(goal or "").strip())
        facts, derived = self._closure()
        if key not in facts:
            return Justification(goal=(goal or "").strip())
        if key in self._facts:
            fact = self._facts[key]
            return Justification(
                goal=(goal or "").strip(),
                complete=True,
                given=True,
                # A conclusion the layer inferred earlier is not an observation.
                derived=(fact.statement,) if fact.source == "derived" else (),
            )
        used: list[str] = []
        for step in self._trace(key, derived, seen=set()):
            for premise in step.premises:
                if premise in self._facts and premise not in used:
                    used.append(premise)
        necessary: list[str] = []
        redundant: list[str] = []
        for premise in used:
            reduced = ReasoningEngine(
                [fact for fact_key, fact in self._facts.items() if fact_key != premise],
                self._rules,
                max_depth=self._max_depth,
            )
            if reduced.query(key).complete:
                redundant.append(premise)
            else:
                necessary.append(premise)
        return Justification(
            goal=(goal or "").strip(),
            complete=True,
            necessary=tuple(necessary),
            redundant=tuple(redundant),
            derived=tuple(
                premise
                for premise in used
                if self._facts[premise].source == "derived"
            ),
        )

    def gaps(self, goal: str, *, max_depth: int = 4, limit: int = 5) -> tuple[Gap, ...]:
        """Run the rules backwards and report what the goal still needs.

        Returns an empty tuple when the goal is already derivable, so callers
        can treat "no gaps" as "the chain is complete". Gaps are ranked by how
        few premises they need, then by confidence: the cheapest way to make
        the goal provable comes first.
        """
        key = _key(goal)
        if not key:
            return ()
        facts, _ = self._closure()
        if key in facts:
            return ()
        found = self._gaps_for(
            key,
            facts,
            depth=1,
            max_depth=max(int(max_depth), 1),
            seen=frozenset({key}),
        )
        found.sort(key=lambda gap: (len(gap.missing), -gap.confidence, gap.rule_id))
        return tuple(found[: max(int(limit), 1)])

    def _gaps_for(
        self,
        target: str,
        facts: dict[str, Fact],
        *,
        depth: int,
        max_depth: int,
        seen: frozenset[str],
    ) -> list[Gap]:
        out: list[Gap] = []
        for rule in self._rules:
            if rule.conclusion != target:
                continue
            missing: list[str] = []
            known = 1.0
            deeper: list[Gap] = []
            for premise in rule.premises:
                if premise in facts:
                    known = min(known, facts[premise].confidence)
                    continue
                missing.append(premise)
                if depth < max_depth and premise not in seen:
                    deeper.extend(
                        self._gaps_for(
                            premise,
                            facts,
                            depth=depth + 1,
                            max_depth=max_depth,
                            seen=seen | {premise},
                        )
                    )
            if not missing:
                continue
            out.append(
                Gap(
                    goal=target,
                    missing=tuple(missing),
                    rule_id=rule.id,
                    confidence=known * rule.confidence,
                    deeper=tuple(deeper[:2]),
                )
            )
        return out


@dataclass(frozen=True)
class CausalEdge:
    cause: str
    effect: str
    strength: float
    observations: int

    def to_dict(self) -> dict[str, Any]:
        return {
            "cause": self.cause,
            "effect": self.effect,
            "strength": round(self.strength, 4),
            "observations": self.observations,
        }


@dataclass(frozen=True)
class CausalPath:
    """The strongest chain of cause→effect edges that ends at one effect."""

    effect: str
    steps: tuple[CausalEdge, ...] = ()
    strength: float = 0.0

    @property
    def cause(self) -> str:
        return self.steps[0].cause if self.steps else ""

    def explain(self) -> str:
        if not self.steps:
            return f"「{self.effect}」没有可解释的因果链。"
        parts = [f"「{self.steps[0].cause}」"]
        for edge in self.steps:
            parts.append(f"→({edge.strength:.2f})「{edge.effect}」")
        return (
            f"「{self.effect}」的最强因果链：" + " ".join(parts)
            + f"（{len(self.steps)} 步，链路强度 {self.strength:.2f}）"
        )

    def to_dict(self) -> dict[str, Any]:
        return {
            "cause": self.cause,
            "effect": self.effect,
            "strength": round(self.strength, 4),
            "steps": [edge.to_dict() for edge in self.steps],
            "explanation": self.explain(),
        }


@dataclass(frozen=True)
class Counterfactual:
    """What would happen to *effect* if *cause* had not happened.

    Reachability alone only says "the cause can lead to the effect". A real
    counterfactual removes the cause and asks whether the effect still has an
    explanation: if it does, the cause was one sufficient route among several;
    if it does not, the cause was necessary.
    """

    cause: str
    effect: str
    reachable: bool = False
    necessary: bool = False
    #: Strongest remaining chain once the cause is removed (0 when none).
    strength_without: float = 0.0
    alternative: CausalPath | None = None

    def explain(self) -> str:
        if not self.reachable:
            return f"「{self.cause}」与「{self.effect}」之间没有因果链，反事实不成立。"
        if self.necessary:
            return (
                f"若「{self.cause}」没有发生，「{self.effect}」将失去解释——"
                "它是必要条件，移除后没有其他根因链可达。"
            )
        alternative = self.alternative
        route = (
            f"「{alternative.cause}」经 {len(alternative.steps)} 步"
            f"（链路强度 {alternative.strength:.2f}）"
            if alternative is not None
            else "其他路径"
        )
        return (
            f"即使「{self.cause}」没有发生，「{self.effect}」仍可由{route}导致——"
            "它只是充分原因之一，不是必要条件。"
        )

    def to_dict(self) -> dict[str, Any]:
        return {
            "cause": self.cause,
            "effect": self.effect,
            "reachable": self.reachable,
            "necessary": self.necessary,
            "strength_without": round(self.strength_without, 4),
            "alternative": (
                self.alternative.to_dict() if self.alternative is not None else None
            ),
            "explanation": self.explain(),
        }


class CausalModel:
    """Weighted cause→effect graph built from time-ordered observations."""

    def __init__(self, *, min_support: int = 2, clock: Any = time.time) -> None:
        self._min_support = max(int(min_support), 1)
        self._clock = clock
        self._pairs: dict[tuple[str, str], dict[str, int]] = defaultdict(
            lambda: {"count": 0, "precede": 0}
        )
        self._cause_total: dict[str, int] = defaultdict(int)

    def observe(
        self,
        cause: str,
        effect: str,
        *,
        cause_ts: float | None = None,
        effect_ts: float | None = None,
    ) -> None:
        left = _key(cause)
        right = _key(effect)
        if not left or not right or left == right:
            return
        record = self._pairs[(left, right)]
        record["count"] += 1
        self._cause_total[left] += 1
        if cause_ts is not None and effect_ts is not None and cause_ts <= effect_ts:
            record["precede"] += 1

    def build(self) -> list[CausalEdge]:
        edges: list[CausalEdge] = []
        for (cause, effect), record in self._pairs.items():
            count = record["count"]
            if count < self._min_support:
                continue
            temporal = record["precede"] / count if count else 0.0
            conditional = count / max(self._cause_total.get(cause, 0), 1)
            strength = max(0.0, min(1.0, temporal * conditional))
            edges.append(
                CausalEdge(
                    cause=cause,
                    effect=effect,
                    strength=strength,
                    observations=count,
                )
            )
        edges.sort(key=lambda edge: edge.strength, reverse=True)
        return edges

    def effects_of(self, cause: str, *, max_depth: int = 4) -> list[tuple[str, float]]:
        return list(self._walk(_key(cause), max_depth=max_depth).items())

    def causes_of(self, effect: str) -> list[CausalEdge]:
        target = _key(effect)
        return [edge for edge in self.build() if edge.effect == target]

    def risks(
        self,
        *,
        effects: Iterable[str] = FAILURE_EFFECTS,
        min_strength: float = 0.6,
        limit: int = 3,
    ) -> list[CausalEdge]:
        """Causes that have repeatedly preceded a bad outcome.

        The graph is usually queried forwards ("what does X cause"); this asks
        the operational question instead: what should be avoided before acting.
        """
        wanted = {_key(item) for item in effects}
        edges = [
            edge
            for edge in self.build()
            if edge.effect in wanted and edge.strength >= min_strength
        ]
        edges.sort(key=lambda edge: (edge.strength, edge.observations), reverse=True)
        return edges[: max(int(limit), 1)]

    def intervene(self, cause: str, *, max_depth: int = 4) -> dict[str, Any]:
        """Propagate an intervention downstream; strengths multiply along a path."""
        start = _key(cause)
        effects = self._walk(start, max_depth=max_depth)
        return {
            "cause": start,
            "effects": [
                {"effect": effect, "strength": round(strength, 4)}
                for effect, strength in sorted(
                    effects.items(), key=lambda item: item[1], reverse=True
                )
            ],
        }

    def counterfactual(self, cause: str, effect: str) -> bool:
        return self.counterfactual_detail(cause, effect).reachable

    def counterfactual_detail(
        self, cause: str, effect: str, *, max_depth: int = 8
    ) -> Counterfactual:
        """Remove *cause* and ask whether *effect* still has an explanation."""
        left = _key(cause)
        target = _key(effect)
        if not left or not target or left == target:
            return Counterfactual(cause=left, effect=target)
        if target not in self._walk(left, max_depth=max_depth):
            return Counterfactual(cause=left, effect=target)
        outgoing, incoming = self._adjacency()
        without = self._strongest_path(
            target,
            outgoing,
            incoming,
            limit=max(int(max_depth), 1),
            blocked=frozenset({left}),
        )
        if without is None:
            return Counterfactual(cause=left, effect=target, reachable=True, necessary=True)
        return Counterfactual(
            cause=left,
            effect=target,
            reachable=True,
            necessary=False,
            strength_without=without.strength,
            alternative=without,
        )

    def _adjacency(self) -> tuple[dict[str, list[CausalEdge]], dict[str, list[CausalEdge]]]:
        outgoing: dict[str, list[CausalEdge]] = defaultdict(list)
        incoming: dict[str, list[CausalEdge]] = defaultdict(list)
        for edge in self.build():
            outgoing[edge.cause].append(edge)
            incoming[edge.effect].append(edge)
        return outgoing, incoming

    def _strongest_path(
        self,
        target: str,
        outgoing: dict[str, list[CausalEdge]],
        incoming: dict[str, list[CausalEdge]],
        *,
        limit: int,
        blocked: frozenset[str] = frozenset(),
    ) -> CausalPath | None:
        """Strongest root→target chain, ignoring the outgoing edges of *blocked*."""
        if target not in incoming:
            return None
        best: list[CausalEdge] = []
        best_score = 0.0
        for root in sorted(outgoing):
            if root in incoming or root in blocked:
                continue
            stack: list[tuple[str, list[CausalEdge], float, frozenset[str]]] = [
                (root, [], 1.0, frozenset({root}))
            ]
            while stack:
                node, path, score, seen = stack.pop()
                if node == target and path:
                    if (
                        not best
                        or score > best_score + 1e-12
                        or (abs(score - best_score) <= 1e-12 and len(path) < len(best))
                    ):
                        best, best_score = path, score
                    continue
                if len(path) >= limit or node in blocked:
                    continue
                for edge in outgoing.get(node, []):
                    if edge.effect in seen:
                        continue
                    stack.append(
                        (
                            edge.effect,
                            [*path, edge],
                            score * edge.strength,
                            seen | {edge.effect},
                        )
                    )
        if best:
            return CausalPath(effect=target, steps=tuple(best), strength=best_score)
        if blocked:
            # A direct edge only counts when its cause is still reachable once
            # the blocked node is gone; otherwise it is a dangling fragment.
            reachable = self._reachable_from_roots(outgoing, incoming, blocked)
            candidates = [
                edge
                for edge in incoming[target]
                if edge.cause not in blocked and edge.cause in reachable
            ]
        else:
            candidates = list(incoming[target])
        direct = max(candidates, key=lambda edge: edge.strength, default=None)
        if direct is None:
            return None
        return CausalPath(effect=target, steps=(direct,), strength=direct.strength)

    def _reachable_from_roots(
        self,
        outgoing: dict[str, list[CausalEdge]],
        incoming: dict[str, list[CausalEdge]],
        blocked: frozenset[str],
    ) -> set[str]:
        """Nodes reachable from a root without passing through *blocked*."""
        seen: set[str] = set()
        frontier = [
            root for root in outgoing if root not in incoming and root not in blocked
        ]
        while frontier:
            node = frontier.pop()
            if node in seen or node in blocked:
                continue
            seen.add(node)
            for edge in outgoing.get(node, []):
                if edge.effect not in seen:
                    frontier.append(edge.effect)
        return seen

    def explain(self, effect: str, *, max_depth: int = 4) -> CausalPath | None:
        """Strongest chain from a root cause to *effect*, or ``None``.

        "Why did this happen?" asks for a cause that itself has no cause, so the
        search starts from every node with no incoming edge and walks forward.
        Strength multiplies along the chain, so the most reliable explanation
        wins; equally strong chains prefer the shorter one. When no root reaches
        the target (every route is part of a cycle) the strongest direct edge is
        reported instead of nothing.
        """
        target = _key(effect)
        if not target:
            return None
        outgoing, incoming = self._adjacency()
        return self._strongest_path(
            target, outgoing, incoming, limit=max(int(max_depth), 1)
        )

    def _walk(self, start: str, *, max_depth: int) -> dict[str, float]:
        adjacency: dict[str, list[CausalEdge]] = defaultdict(list)
        for edge in self.build():
            adjacency[edge.cause].append(edge)
        reached: dict[str, float] = {}
        frontier: list[tuple[str, float, int]] = [(start, 1.0, 0)]
        visited: set[str] = {start}
        while frontier:
            node, strength, depth = frontier.pop(0)
            if depth >= max_depth:
                continue
            for edge in adjacency.get(node, []):
                propagated = strength * edge.strength
                if propagated <= 0:
                    continue
                if propagated > reached.get(edge.effect, 0.0):
                    reached[edge.effect] = propagated
                if edge.effect not in visited:
                    visited.add(edge.effect)
                    frontier.append((edge.effect, propagated, depth + 1))
        return reached


__all__ = [
    "FAILURE_EFFECTS",
    "CausalEdge",
    "CausalModel",
    "CausalPath",
    "Counterfactual",
    "Fact",
    "Gap",
    "Justification",
    "ReasoningChain",
    "ReasoningEngine",
    "ReasoningStep",
    "Rule",
]
