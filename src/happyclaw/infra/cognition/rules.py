"""Induce if-then rules from unlabeled text.

The reasoner can chain rules, but until now every rule came from the caller or
from the causal journal. Documents often state rules directly — 「如果 磁盘 满
那么 写入 失败」「内存 不足 导致 服务 崩溃」— and a rule that repeats across
documents is as much learned knowledge as a co-occurring n-gram. This module
extracts those statements, counts their support and exposes them as
:class:`Rule` objects the service can merge into a turn's rule base.

Extraction is deliberately conservative: only explicit connectives count, the
premise and conclusion must be non-empty and different, and a rule needs
:data:`MIN_SUPPORT` documents before it is usable. One sentence is an anecdote,
not a rule. Conjunctions split a premise group into several premises; an
alternation ("或") produces one rule per alternative, so "either condition is
enough" is represented faithfully instead of as one inseparable premise.
"""

from __future__ import annotations

import hashlib
import re
import time
from collections.abc import Callable, Iterable, Sequence
from dataclasses import dataclass
from typing import Any

from happyclaw.infra.cognition.paths import cognition_root
from happyclaw.infra.cognition.reasoning import Rule, _key
from happyclaw.infra.evolution.storage import JsonStore
from happyclaw.infra.utils.paths import PathLayout

#: A rule must be stated in at least this many documents before it is usable.
MIN_SUPPORT = 2

#: Confidence ceiling for an induced rule: text is evidence, not proof.
MAX_CONFIDENCE = 0.9

#: Keep the book bounded; the best-supported rules survive.
MAX_RULES = 200

#: Explicit connectives. Each pattern yields a premise and a conclusion group.
_PATTERNS: tuple[re.Pattern[str], ...] = (
    re.compile(
        r"如果\s*(?P<premise>[^，,。；;]+?)\s*[，,]?\s*(?:那么|就|则)\s*(?P<conclusion>[^，,。；;]+)"
    ),
    re.compile(r"若\s*(?P<premise>[^，,。；;]+?)\s*[，,]?\s*则\s*(?P<conclusion>[^，,。；;]+)"),
    re.compile(r"只要\s*(?P<premise>[^，,。；;]+?)\s*[，,]?\s*就\s*(?P<conclusion>[^，,。；;]+)"),
    re.compile(r"(?P<premise>[^，,。；;]+?)\s*(?:导致|引起|意味着|说明)\s*(?P<conclusion>[^，,。；;]+)"),
    re.compile(
        r"\bif\s+(?P<premise>[^,.;]+?)\s*,?\s*then\s+(?P<conclusion>[^,.;]+)",
        re.IGNORECASE,
    ),
    re.compile(
        r"(?P<premise>[^,.;]+?)\s+(?:causes|implies|leads to)\s+(?P<conclusion>[^,.;]+)",
        re.IGNORECASE,
    ),
)


def _doc_id(text: str) -> str:
    return hashlib.sha1(text.encode("utf-8")).hexdigest()[:10]


#: Conjunctions that split one premise group into several premises.
_CONJUNCTIONS = re.compile(r"\s*(?:并且|而且|同时|且|以及|、|\band\b|\s+和\s+)\s*")

#: Alternations: each alternative yields its own rule, so that 「A 或 B」
#: means "either condition is enough" rather than one inseparable premise.
_ALTERNATIONS = re.compile(r"\s*(?:或者|或|\bor\b)\s*")


def _premises(text: str) -> tuple[str, ...]:
    """Split a premise group on explicit conjunctions.

    「磁盘 满 并且 服务 停止」 is two premises, not one: the reasoner must know
    that both conditions are required, otherwise a half-satisfied rule fires.
    """
    parts = [_key(part) for part in _CONJUNCTIONS.split(text or "")]
    return tuple(dict.fromkeys(part for part in parts if part))


def _alternative_sets(text: str) -> list[tuple[str, ...]]:
    """The premise tuples implied by one premise group.

    「磁盘 满 或 服务 停止」 states one rule with two ways to satisfy it, so
    it is read as two rules with a single premise each; 「A 且 B 或 C」 yields
    two tuples: ``(A, B)`` and ``(C)``.
    """
    sets: list[tuple[str, ...]] = []
    for part in _ALTERNATIONS.split(text or ""):
        premises = _premises(part)
        if premises and premises not in sets:
            sets.append(premises)
    return sets or [_premises(text or "")]


def _rule_id(premises: Sequence[str], conclusion: str) -> str:
    digest = hashlib.sha1(f"{'&'.join(premises)}=>{conclusion}".encode()).hexdigest()[:8]
    return f"learned-{digest}"


def extract_rules(text: str) -> list[tuple[tuple[str, ...], str]]:
    """Explicit ``(premises, conclusion)`` pairs stated in one document."""
    found: list[tuple[tuple[str, ...], str]] = []
    for pattern in _PATTERNS:
        for match in pattern.finditer(text or ""):
            conclusion = _key(match.group("conclusion"))
            if not conclusion:
                continue
            for premises in _alternative_sets(match.group("premise")):
                if not premises or conclusion in premises:
                    continue
                pair = (premises, conclusion)
                if pair not in found:
                    found.append(pair)
    return found


@dataclass(frozen=True)
class LearnedRule:
    """A rule induced from text, with the documents that stated it."""

    id: str
    premises: tuple[str, ...]
    conclusion: str
    support: int
    confidence: float
    evidence: tuple[str, ...] = ()
    updated_at: int = 0

    def to_rule(self) -> Rule:
        return Rule.of(
            self.id,
            self.premises,
            self.conclusion,
            self.confidence,
            explanation=f"从 {self.support} 篇材料归纳",
        )

    def to_dict(self) -> dict[str, Any]:
        return {
            "id": self.id,
            "premises": list(self.premises),
            "conclusion": self.conclusion,
            "support": self.support,
            "confidence": round(self.confidence, 4),
            "evidence": list(self.evidence),
            "updated_at": self.updated_at,
        }

    @classmethod
    def from_dict(cls, payload: Any) -> LearnedRule | None:
        if not isinstance(payload, dict):
            return None
        # Older records stored a single ``premise``; a conjunction there still
        # splits, so both shapes read back as a premise tuple.
        raw = payload.get("premises")
        if isinstance(raw, list):
            premises = tuple(
                dict.fromkeys(_key(str(item)) for item in raw if str(item).strip())
            )
        else:
            premises = _premises(str(payload.get("premise") or ""))
        conclusion = _key(str(payload.get("conclusion") or ""))
        if not premises or not conclusion:
            return None
        return cls(
            id=str(payload.get("id") or _rule_id(premises, conclusion)),
            premises=premises,
            conclusion=conclusion,
            support=max(int(payload.get("support") or 0), 0),
            confidence=max(0.0, min(1.0, float(payload.get("confidence") or 0.0))),
            evidence=tuple(
                str(item) for item in payload.get("evidence") or [] if str(item)
            ),
            updated_at=int(payload.get("updated_at") or 0),
        )


class RuleBook:
    """Persist induced rules and hand the supported ones to the reasoner."""

    def __init__(self, paths: PathLayout, *, clock: Callable[[], float] = time.time) -> None:
        self._store = JsonStore(cognition_root(paths) / "rules")
        self._clock = clock

    def _raw(self) -> list[LearnedRule]:
        payload = self._store.read("rules.json", [])
        if not isinstance(payload, list):
            return []
        return [
            rule
            for rule in (LearnedRule.from_dict(item) for item in payload)
            if rule is not None
        ]

    def _write(self, records: Sequence[LearnedRule]) -> None:
        kept = sorted(records, key=lambda item: (item.support, item.confidence), reverse=True)
        self._store.write("rules.json", [item.to_dict() for item in kept[:MAX_RULES]])

    def ingest(self, documents: Iterable[str]) -> list[LearnedRule]:
        """Extract rules from a batch and merge them into the book.

        A document that states the same rule twice counts once: support is the
        number of documents, not the number of sentences.
        """
        docs = [(text or "").strip() for text in documents]
        docs = [text for text in docs if text]
        if not docs:
            return []
        records = {rule.id: rule for rule in self._raw()}
        touched: dict[str, LearnedRule] = {}
        now = int(self._clock())
        for text in docs:
            doc_id = _doc_id(text)
            for premises, conclusion in extract_rules(text):
                rule_id = _rule_id(premises, conclusion)
                current = records.get(rule_id)
                if current is not None and doc_id in current.evidence:
                    continue
                support = (current.support if current else 0) + 1
                evidence = tuple(
                    dict.fromkeys([*(current.evidence if current else ()), doc_id])
                )[-5:]
                updated = LearnedRule(
                    id=rule_id,
                    premises=premises,
                    conclusion=conclusion,
                    support=support,
                    confidence=min(MAX_CONFIDENCE, 0.5 + 0.1 * (support - 1)),
                    evidence=evidence,
                    updated_at=now,
                )
                records[rule_id] = updated
                touched[rule_id] = updated
        if touched:
            self._write(list(records.values()))
        return list(touched.values())

    def rules(self, *, min_support: int = MIN_SUPPORT) -> list[Rule]:
        """Rules supported by enough documents, strongest first."""
        threshold = max(int(min_support), 1)
        supported = [rule for rule in self._raw() if rule.support >= threshold]
        supported.sort(key=lambda item: (item.confidence, item.support), reverse=True)
        return [rule.to_rule() for rule in supported]

    def list_rules(self, *, limit: int = 50) -> list[LearnedRule]:
        records = self._raw()
        records.sort(key=lambda item: (item.support, item.confidence), reverse=True)
        return records[: max(int(limit), 1)]

    def stats(self) -> dict[str, Any]:
        records = self._raw()
        usable = sum(1 for item in records if item.support >= MIN_SUPPORT)
        return {
            "total": len(records),
            "usable": usable,
            "reason": (
                f"{usable} 条规则达到最小支持 {MIN_SUPPORT}"
                if usable
                else f"还没有规则达到最小支持 {MIN_SUPPORT}"
            ),
        }


__all__ = [
    "MAX_CONFIDENCE",
    "MAX_RULES",
    "MIN_SUPPORT",
    "LearnedRule",
    "RuleBook",
    "extract_rules",
]
