"""Fuse percepts from different modalities into one context.

Fusion is deliberately deterministic and model-free: each percept already
carries a text projection (caption, transcript, OCR, raw text) and optionally an
embedding. The fuser builds a single text view, a weighted embedding and the
cross-modal links that later reasoning steps can cite. It also compares the
numbers each modality reports for the same entity: agreement links the
modalities, disagreement becomes a conflict premise of its own.
"""

from __future__ import annotations

import re
from collections.abc import Callable, Iterable, Sequence

from happyclaw.infra.cognition.schema import (
    MODALITY_RELIABILITY,
    CrossModalLink,
    ModalConflict,
    Modality,
    ModalTrend,
    Percept,
    UnifiedContext,
)
from happyclaw.infra.cognition.trust import ModalityTrust
from happyclaw.infra.cognition.vectors import (
    DEFAULT_DIM,
    hash_embed,
    jaccard,
    mean_vector,
    tokenize,
)

Embedder = Callable[[str], Sequence[float]]

_NUMBER = re.compile(r"^[-+]?(?:\d+(?:\.\d+)?|\.\d+)[%％]?$")
#: Values closer than this are treated as the same measurement, so 98 and 97
#: do not count as a conflict but 98 and 62 do.
_RELATIVE_TOLERANCE = 0.05
_ABSOLUTE_TOLERANCE = 1.0
#: Each conflict lowers the confidence of the fused view.
_CONFLICT_PENALTY = 0.1
#: A stale conflict is explained by time, so it costs half as much confidence.
_STALE_PENALTY_FACTOR = 0.5
#: Observations further apart than this are treated as possibly stale.
DEFAULT_STALE_AFTER = 300

#: Link kinds. A shared entity is found by token overlap; a shared measurement
#: is found when two modalities report the same value for the same entity.
KIND_SHARED_ENTITY = "shared_entity"
KIND_SHARED_MEASUREMENT = "shared_measurement"


def _measurements(content: str) -> list[tuple[str, float]]:
    """``(entity, value)`` pairs read off one text projection."""
    tokens = tokenize(content)
    out: list[tuple[str, float]] = []
    for index, token in enumerate(tokens):
        if not _NUMBER.match(token):
            continue
        try:
            value = float(token.rstrip("%％"))
        except ValueError:
            continue
        entity = ""
        for back in range(index - 1, max(index - 4, -1), -1):
            candidate = tokens[back]
            if _NUMBER.match(candidate):
                continue
            if not candidate.strip("，。：；、,.;:"):
                continue
            entity = candidate
            break
        if entity:
            out.append((entity, value))
    return out


def _disagree(left: float, right: float) -> bool:
    return abs(left - right) > max(_ABSOLUTE_TOLERANCE, _RELATIVE_TOLERANCE * max(abs(left), abs(right)))


class MultimodalFuser:
    """Turn a bag of percepts into a :class:`UnifiedContext`."""

    def __init__(
        self,
        *,
        embedder: Embedder | None = None,
        dim: int = DEFAULT_DIM,
        link_threshold: float = 0.25,
        stale_after: int = DEFAULT_STALE_AFTER,
        trust: ModalityTrust | None = None,
    ) -> None:
        self._embedder = embedder
        self._dim = dim
        self._link_threshold = max(0.0, min(1.0, link_threshold))
        self._stale_after = max(int(stale_after), 0)
        #: Optional learned trust: a stale loser loses part of its weight.
        self._trust = trust

    def embed(self, text: str) -> tuple[float, ...]:
        if self._embedder is not None:
            vector = tuple(float(value) for value in self._embedder(text))
            if vector:
                return vector
        return hash_embed(text, self._dim)

    def fuse(self, percepts: Iterable[Percept]) -> UnifiedContext:
        items = self._prepare(percepts)
        if not items:
            return UnifiedContext(text="", embedding=(), percepts=(), confidence=0.0)

        text = "\n".join(f"[{item.modality.value}] {item.content}" for item in items)
        links = self._link(items)
        links = [*links, *self._agreement_links(items, links)]
        conflicts = self._conflicts(items)
        trends = self._trends(items)
        if self._trust is not None:
            # A stale observation that lost a conflict is evidence about the
            # modality, not just about this reading: record it before weighing.
            for conflict in conflicts:
                if not conflict.stale:
                    continue
                stale = (
                    conflict.left_modality
                    if conflict.stale_id == conflict.left_id
                    else conflict.right_modality
                )
                winner = (
                    conflict.right_modality
                    if conflict.stale_id == conflict.left_id
                    else conflict.left_modality
                )
                try:
                    self._trust.record_stale_loss(Modality(stale))
                    self._trust.record_stale_win(Modality(winner))
                except ValueError:
                    continue
        trust_values = self._trust.values() if self._trust is not None else {}

        def reliability_of(item: Percept) -> float:
            base = MODALITY_RELIABILITY.get(item.modality, 0.5)
            return base * trust_values.get(item.modality.value, 1.0)

        weights = [reliability_of(item) * max(item.confidence, 0.0) for item in items]
        embedding = mean_vector([item.embedding for item in items], weights)
        if not embedding:
            embedding = self.embed(text)

        coverage: dict[str, int] = {}
        for item in items:
            coverage[item.modality.value] = coverage.get(item.modality.value, 0) + 1

        reliability = [reliability_of(item) for item in items]
        total = sum(reliability)
        confidence = (
            sum(
                weight * max(item.confidence, 0.0)
                for weight, item in zip(reliability, items, strict=True)
            )
            / total
            if total > 0
            else 0.0
        )
        if conflicts:
            # A disagreement explained by time is less alarming than a live one.
            penalty = sum(
                _CONFLICT_PENALTY * (_STALE_PENALTY_FACTOR if conflict.stale else 1.0)
                for conflict in conflicts
            )
            confidence = max(0.0, confidence - penalty)
        return UnifiedContext(
            text=text,
            embedding=embedding,
            percepts=tuple(items),
            links=tuple(links),
            coverage=coverage,
            confidence=confidence,
            facts=self._facts(items, links, conflicts, trends),
            conflicts=tuple(conflicts),
            trends=tuple(trends),
        )

    # -- internals --------------------------------------------------------

    def _prepare(self, percepts: Iterable[Percept]) -> list[Percept]:
        prepared: list[Percept] = []
        seen: set[tuple[str, str]] = set()
        for item in percepts:
            content = (item.content or "").strip()
            if not content:
                continue
            key = (item.modality.value, content)
            if key in seen:
                continue
            seen.add(key)
            embedding = item.embedding or self.embed(content)
            prepared.append(
                Percept(
                    id=item.id,
                    modality=item.modality,
                    content=content,
                    uri=item.uri,
                    embedding=tuple(embedding),
                    confidence=max(0.0, min(1.0, item.confidence)),
                    metadata=item.metadata,
                    created_at=item.created_at,
                )
            )
        return prepared

    def _link(self, items: list[Percept]) -> list[CrossModalLink]:
        tokens = [tokenize(item.content) for item in items]
        links: list[CrossModalLink] = []
        for left in range(len(items)):
            for right in range(left + 1, len(items)):
                if items[left].modality == items[right].modality:
                    continue
                score = jaccard(tokens[left], tokens[right])
                if score < self._link_threshold:
                    continue
                shared = set(tokens[left]) & set(tokens[right])
                links.append(
                    CrossModalLink(
                        source_id=items[left].id,
                        target_id=items[right].id,
                        kind=KIND_SHARED_ENTITY,
                        weight=score,
                        # Longest tokens first: they carry the most meaning.
                        shared=tuple(sorted(shared, key=lambda token: (-len(token), token))),
                    )
                )
        links.sort(key=lambda link: link.weight, reverse=True)
        return links

    def _agreement_links(
        self, items: list[Percept], links: Sequence[CrossModalLink]
    ) -> list[CrossModalLink]:
        """Cross-modal pairs that measure the same entity the same way.

        Token overlap finds modalities that talk about the same thing; an
        agreeing measurement finds them even when the wording differs (``内存
        使用率 98`` vs ``内存 98%``). Agreement is positive evidence: it is a
        link with a premise of its own, not a conflict.
        """
        measured = [(item, _measurements(item.content)) for item in items]
        out: list[CrossModalLink] = []
        seen: set[tuple[str, str, str]] = set()
        for left in range(len(measured)):
            left_item, left_values = measured[left]
            if not left_values:
                continue
            for right in range(left + 1, len(measured)):
                right_item, right_values = measured[right]
                if left_item.modality == right_item.modality or not right_values:
                    continue
                others = dict(right_values)
                for entity, value in left_values:
                    other = others.get(entity)
                    if other is None or _disagree(value, other):
                        continue
                    key = (entity, left_item.id, right_item.id)
                    if key in seen:
                        continue
                    seen.add(key)
                    out.append(
                        CrossModalLink(
                            source_id=left_item.id,
                            target_id=right_item.id,
                            kind=KIND_SHARED_MEASUREMENT,
                            weight=1.0,
                            shared=(entity,),
                        )
                    )
        out.sort(key=lambda link: (link.source_id, link.target_id, link.shared))
        return out

    def _conflicts(self, items: list[Percept]) -> list[ModalConflict]:
        """Entities two modalities measure differently."""
        measured = [(item, _measurements(item.content)) for item in items]
        out: list[ModalConflict] = []
        seen: set[tuple[str, str, str, float, float]] = set()
        for left in range(len(measured)):
            left_item, left_values = measured[left]
            if not left_values:
                continue
            for right in range(left + 1, len(measured)):
                right_item, right_values = measured[right]
                if left_item.modality == right_item.modality or not right_values:
                    continue
                others = dict(right_values)
                for entity, value in left_values:
                    other = others.get(entity)
                    if other is None or not _disagree(value, other):
                        continue
                    key = (
                        entity,
                        left_item.modality.value,
                        right_item.modality.value,
                        value,
                        other,
                    )
                    if key in seen:
                        continue
                    seen.add(key)
                    stale_id, stale_seconds = self._staleness(left_item, right_item)
                    detail = (
                        f"{left_item.modality.value} 称「{entity}」为 {value:g}，"
                        f"{right_item.modality.value} 称 {other:g}"
                    )
                    if stale_id:
                        older = (
                            left_item if stale_id == left_item.id else right_item
                        )
                        detail += (
                            f"（{older.modality.value} 的观测早 {stale_seconds} 秒，"
                            "可能已过期）"
                        )
                    out.append(
                        ModalConflict(
                            entity=entity,
                            left_id=left_item.id,
                            right_id=right_item.id,
                            left_modality=left_item.modality.value,
                            right_modality=right_item.modality.value,
                            left_value=value,
                            right_value=other,
                            detail=detail,
                            stale_id=stale_id,
                            stale_seconds=stale_seconds,
                        )
                    )
        out.sort(key=lambda conflict: (conflict.entity, conflict.left_modality))
        return out

    def _staleness(self, left: Percept, right: Percept) -> tuple[str, int]:
        """The older percept and the gap, when the gap exceeds the window."""
        if not left.created_at or not right.created_at:
            return "", 0
        gap = abs(left.created_at - right.created_at)
        if gap < self._stale_after:
            return "", 0
        older = left if left.created_at < right.created_at else right
        return older.id, gap

    def _trends(self, items: list[Percept]) -> list[ModalTrend]:
        """Entities whose value moved between two timed cross-modal readings."""
        measured = [(item, _measurements(item.content)) for item in items]
        out: list[ModalTrend] = []
        seen: set[tuple[str, str, str]] = set()
        for left in range(len(measured)):
            left_item, left_values = measured[left]
            if not left_values or not left_item.created_at:
                continue
            for right in range(left + 1, len(measured)):
                right_item, right_values = measured[right]
                if (
                    left_item.modality == right_item.modality
                    or not right_values
                    or not right_item.created_at
                ):
                    continue
                others = dict(right_values)
                for entity, value in left_values:
                    other = others.get(entity)
                    if other is None or not _disagree(value, other):
                        continue
                    if left_item.created_at <= right_item.created_at:
                        first, last = left_item, right_item
                        first_value, last_value = value, other
                    else:
                        first, last = right_item, left_item
                        first_value, last_value = other, value
                    key = (entity, first.id, last.id)
                    if key in seen:
                        continue
                    seen.add(key)
                    out.append(
                        ModalTrend(
                            entity=entity,
                            first_id=first.id,
                            last_id=last.id,
                            first_modality=first.modality.value,
                            last_modality=last.modality.value,
                            first_value=first_value,
                            last_value=last_value,
                        )
                    )
        out.sort(key=lambda trend: (trend.entity, trend.first_id))
        return out

    def _facts(
        self,
        items: list[Percept],
        links: list[CrossModalLink],
        conflicts: Sequence[ModalConflict] = (),
        trends: Sequence[ModalTrend] = (),
    ) -> tuple[str, ...]:
        """Turn cross-modal links and conflicts into citable premises."""
        by_id = {item.id: item for item in items}
        facts: list[str] = []
        # Conflicts go first: they are the most actionable premises, and the
        # cap below must never truncate them away.
        for conflict in conflicts:
            # The numbers live in ``detail``; the premise stays stable so a rule
            # can be written once and fire for any pair of values.
            fact = (
                f"「{conflict.entity}」在 {conflict.left_modality} 与 "
                f"{conflict.right_modality} 上数值不一致"
            )
            if fact not in facts:
                facts.append(fact)
            if conflict.stale:
                # A second premise separates "they disagree" from "one reading
                # is old", so a rule can prefer the newer observation.
                stale_modality = (
                    conflict.left_modality
                    if conflict.stale_id == conflict.left_id
                    else conflict.right_modality
                )
                stale_fact = f"「{conflict.entity}」的 {stale_modality} 观测已过期"
                if stale_fact not in facts:
                    facts.append(stale_fact)
        # Agreement is positive evidence: cite it before the lexical links, so
        # a rule can rely on corroboration even when the wording differs.
        for link in links:
            if link.kind != KIND_SHARED_MEASUREMENT:
                continue
            source = by_id.get(link.source_id)
            target = by_id.get(link.target_id)
            if source is None or target is None:
                continue
            for entity in link.shared[:1]:
                fact = (
                    f"「{entity}」在 {source.modality.value} 与 "
                    f"{target.modality.value} 上数值一致"
                )
                if fact not in facts:
                    facts.append(fact)
        for trend in trends:
            # A moved value is information, not a fault: cite the direction.
            if trend.detail not in facts:
                facts.append(trend.detail)
        for link in links:
            source = by_id.get(link.source_id)
            target = by_id.get(link.target_id)
            if source is None or target is None:
                continue
            for entity in link.shared[:3]:
                fact = (
                    f"「{entity}」同时出现在 "
                    f"{source.modality.value} 与 {target.modality.value}"
                )
                if fact not in facts:
                    facts.append(fact)
        return tuple(facts[:10])


__all__ = [
    "KIND_SHARED_ENTITY",
    "KIND_SHARED_MEASUREMENT",
    "Embedder",
    "MultimodalFuser",
]
