"""Unified representation for multimodal percepts.

Every input — text, image caption, audio transcript, video summary, file
excerpt or structured record — is normalised into a :class:`Percept` with a
text projection and an embedding. :class:`UnifiedContext` is the fused view the
reasoning and memory layers consume, so downstream code never branches on the
raw modality.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from enum import StrEnum
from typing import Any


class Modality(StrEnum):
    TEXT = "text"
    IMAGE = "image"
    AUDIO = "audio"
    VIDEO = "video"
    FILE = "file"
    STRUCTURED = "structured"


#: How much a modality's text projection can be trusted during fusion.
MODALITY_RELIABILITY: dict[Modality, float] = {
    Modality.TEXT: 1.0,
    Modality.STRUCTURED: 0.95,
    Modality.IMAGE: 0.8,
    Modality.AUDIO: 0.75,
    Modality.VIDEO: 0.7,
    Modality.FILE: 0.6,
}


@dataclass(frozen=True)
class Percept:
    """One normalised observation from any modality."""

    id: str
    modality: Modality
    content: str
    uri: str = ""
    embedding: tuple[float, ...] = ()
    confidence: float = 1.0
    metadata: dict[str, Any] = field(default_factory=dict)
    created_at: int = 0

    def to_dict(self) -> dict[str, Any]:
        return {
            "id": self.id,
            "modality": self.modality.value,
            "content": self.content,
            "uri": self.uri,
            "confidence": round(self.confidence, 4),
            "metadata": self.metadata,
            "created_at": self.created_at,
        }

    @classmethod
    def from_dict(cls, payload: Any) -> Percept | None:
        if not isinstance(payload, dict):
            return None
        raw_modality = str(payload.get("modality") or "text").lower()
        try:
            modality = Modality(raw_modality)
        except ValueError:
            modality = Modality.TEXT
        content = str(payload.get("content") or "").strip()
        if not content:
            return None
        metadata = payload.get("metadata")
        try:
            confidence = float(payload.get("confidence", 1.0))
        except (TypeError, ValueError):
            confidence = 1.0
        return cls(
            id=str(payload.get("id") or ""),
            modality=modality,
            content=content,
            uri=str(payload.get("uri") or ""),
            confidence=max(0.0, min(1.0, confidence)),
            metadata=metadata if isinstance(metadata, dict) else {},
            created_at=int(payload.get("created_at") or 0),
        )


@dataclass(frozen=True)
class CrossModalLink:
    """A semantic bridge between two percepts of different modalities."""

    source_id: str
    target_id: str
    kind: str
    weight: float
    shared: tuple[str, ...] = ()

    def to_dict(self) -> dict[str, Any]:
        return {
            "source_id": self.source_id,
            "target_id": self.target_id,
            "kind": self.kind,
            "weight": round(self.weight, 4),
            "shared": list(self.shared),
        }


@dataclass(frozen=True)
class ModalConflict:
    """Two modalities report different values for the same measured entity.

    A conflict is not a link failure: the modalities agree on *what* is being
    talked about (the entity) and disagree on *how much*. That is exactly the
    case where a human would stop and check, so it becomes a premise of its own.

    When one observation is much older than the other, the disagreement may be
    staleness rather than a real contradiction: ``stale_id`` names the older
    percept and ``stale_seconds`` says by how much, so the caller can prefer the
    newer reading instead of escalating to a human.
    """

    entity: str
    left_id: str
    right_id: str
    left_modality: str
    right_modality: str
    left_value: float
    right_value: float
    detail: str = ""
    #: The percept whose observation is older than the staleness window.
    stale_id: str = ""
    stale_seconds: int = 0

    @property
    def stale(self) -> bool:
        return bool(self.stale_id)

    def to_dict(self) -> dict[str, Any]:
        return {
            "entity": self.entity,
            "left_id": self.left_id,
            "right_id": self.right_id,
            "left_modality": self.left_modality,
            "right_modality": self.right_modality,
            "left_value": self.left_value,
            "right_value": self.right_value,
            "detail": self.detail,
            "stale_id": self.stale_id,
            "stale_seconds": self.stale_seconds,
            "stale": self.stale,
        }


@dataclass(frozen=True)
class ModalTrend:
    """The same measured entity moved between two observations.

    A disagreement with timestamps is not only a conflict: the value may simply
    have changed. Recording the direction turns "they disagree" into "it rose
    from 62 to 98", which is the premise a capacity rule actually needs.
    """

    entity: str
    first_id: str
    last_id: str
    first_modality: str
    last_modality: str
    first_value: float
    last_value: float

    @property
    def delta(self) -> float:
        return self.last_value - self.first_value

    @property
    def direction(self) -> str:
        return "上升" if self.delta > 0 else "下降"

    @property
    def detail(self) -> str:
        return (
            f"「{self.entity}」从 {self.first_value:g} 变为 {self.last_value:g}"
            f"（{self.first_modality} → {self.last_modality}）"
        )

    def to_dict(self) -> dict[str, Any]:
        return {
            "entity": self.entity,
            "first_id": self.first_id,
            "last_id": self.last_id,
            "first_modality": self.first_modality,
            "last_modality": self.last_modality,
            "first_value": self.first_value,
            "last_value": self.last_value,
            "delta": round(self.delta, 4),
            "direction": self.direction,
            "detail": self.detail,
        }


@dataclass(frozen=True)
class UnifiedContext:
    """Fused, modality-agnostic view of one observation window."""

    text: str
    embedding: tuple[float, ...]
    percepts: tuple[Percept, ...]
    links: tuple[CrossModalLink, ...] = ()
    coverage: dict[str, int] = field(default_factory=dict)
    confidence: float = 0.0
    #: Association premises derived from ``links``; the reasoning engine can
    #: consume them without the caller restating what the fuser already knows.
    facts: tuple[str, ...] = ()
    #: Entities the modalities disagree about, with both values.
    conflicts: tuple[ModalConflict, ...] = ()
    #: Entities whose value moved between two timed observations.
    trends: tuple[ModalTrend, ...] = ()

    def to_dict(self) -> dict[str, Any]:
        return {
            "text": self.text,
            "embedding_dim": len(self.embedding),
            "percepts": [item.to_dict() for item in self.percepts],
            "links": [item.to_dict() for item in self.links],
            "coverage": self.coverage,
            "confidence": round(self.confidence, 4),
            "facts": list(self.facts),
            "conflicts": [item.to_dict() for item in self.conflicts],
            "trends": [item.to_dict() for item in self.trends],
        }


__all__ = [
    "MODALITY_RELIABILITY",
    "CrossModalLink",
    "ModalConflict",
    "ModalTrend",
    "Modality",
    "Percept",
    "UnifiedContext",
]
