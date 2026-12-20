"""Causal observations accumulated from finished turns.

The causal model itself is deterministic and caller-driven; this journal is what
makes it *data-driven*. Every finished turn contributes the associations it
actually exhibited — a tool that ran, an error that surfaced — ordered in time,
so ``CausalModel`` can weigh temporal consistency instead of trusting a
hand-written list.

The journal is deliberately small and bounded: it keeps the most recent
observations, because causal strength should reflect current behaviour rather
than everything that ever happened.
"""

from __future__ import annotations

import hashlib
import time
from collections.abc import Callable, Iterable
from dataclasses import dataclass
from typing import Any

from happyclaw.infra.cognition.paths import cognition_root
from happyclaw.infra.cognition.reasoning import CausalEdge, CausalModel, Rule
from happyclaw.infra.evolution.storage import JsonStore
from happyclaw.infra.utils.paths import PathLayout

#: How many observations to keep. Older ones fall off the front. Kept small on
#: purpose: the file is rewritten once per turn, and causal strength should
#: reflect current behaviour rather than everything that ever happened.
DEFAULT_MAX_OBSERVATIONS = 500


@dataclass(frozen=True)
class CausalObservation:
    """One observed ``cause → effect`` pair with its temporal order."""

    cause: str
    effect: str
    cause_ts: float = 0.0
    effect_ts: float = 0.0

    def to_dict(self) -> dict[str, Any]:
        return {
            "cause": self.cause,
            "effect": self.effect,
            "cause_ts": self.cause_ts,
            "effect_ts": self.effect_ts,
        }

    @classmethod
    def from_dict(cls, payload: Any) -> CausalObservation | None:
        if not isinstance(payload, dict):
            return None
        cause = str(payload.get("cause") or "").strip()
        effect = str(payload.get("effect") or "").strip()
        if not cause or not effect:
            return None
        return cls(
            cause=cause,
            effect=effect,
            cause_ts=_as_float(payload.get("cause_ts")),
            effect_ts=_as_float(payload.get("effect_ts")),
        )


def _as_float(value: Any) -> float:
    try:
        return float(value)
    except (TypeError, ValueError):
        return 0.0


class CausalJournal:
    """Bounded, append-mostly store of observed cause→effect pairs."""

    def __init__(
        self,
        paths: PathLayout,
        *,
        max_observations: int = DEFAULT_MAX_OBSERVATIONS,
        clock: Callable[[], float] = time.time,
    ) -> None:
        self._store = JsonStore(cognition_root(paths) / "causal")
        self._max = max(int(max_observations), 1)
        self._clock = clock

    def observations(self) -> list[CausalObservation]:
        payload = self._store.read("journal.json", {})
        raw = payload.get("observations") if isinstance(payload, dict) else None
        if not isinstance(raw, list):
            return []
        return [
            observation
            for observation in (CausalObservation.from_dict(item) for item in raw)
            if observation is not None
        ]

    def record(self, observations: Iterable[CausalObservation]) -> int:
        """Append observations, keeping only the most recent ``max``."""
        incoming = [
            item
            for item in observations
            if item.cause.strip() and item.effect.strip()
        ]
        if not incoming:
            return len(self.observations())
        kept = [*self.observations(), *incoming][-self._max :]
        self._store.write(
            "journal.json",
            {
                "observations": [item.to_dict() for item in kept],
                "updated_at": int(self._clock()),
            },
        )
        return len(kept)

    def stats(self) -> dict[str, Any]:
        observations = self.observations()
        causes = {item.cause for item in observations}
        effects = {item.effect for item in observations}
        return {
            "observations": len(observations),
            "causes": len(causes),
            "effects": len(effects),
        }

    def as_dicts(self) -> list[dict[str, Any]]:
        return [item.to_dict() for item in self.observations()]

    def rules(
        self,
        *,
        min_support: int = 2,
        min_strength: float = 0.3,
    ) -> tuple[Rule, ...]:
        """Turn strong causal edges into if-then rules the reasoner can use.

        This is the bridge from *observed* association to *deductive* premise:
        once ``工具 shell → 任务失败`` is strong enough, stating "本次使用了工具
        shell" is enough to derive "任务失败".
        """
        observations = self.observations()
        if not observations:
            return ()
        model = CausalModel(min_support=min_support)
        for item in observations:
            model.observe(
                item.cause,
                item.effect,
                cause_ts=item.cause_ts,
                effect_ts=item.effect_ts,
            )
        out: list[Rule] = []
        for edge in model.build():
            if edge.strength < min_strength:
                continue
            digest = hashlib.sha1(f"{edge.cause}->{edge.effect}".encode()).hexdigest()[:8]
            out.append(
                Rule.of(
                    f"causal-{digest}",
                    (edge.cause,),
                    edge.effect,
                    edge.strength,
                    f"由 {edge.observations} 次回合观测归纳（强度 {edge.strength:.2f}）",
                )
            )
        return tuple(out)


    def risks(
        self,
        *,
        min_support: int = 2,
        min_strength: float = 0.6,
        limit: int = 3,
    ) -> list[CausalEdge]:
        """Causes that have repeatedly preceded a failed turn.

        The middleware puts these in front of the model before it acts, so a
        pattern the system learned the hard way is not repeated silently.
        """
        observations = self.observations()
        if not observations:
            return []
        model = CausalModel(min_support=min_support)
        for item in observations:
            model.observe(
                item.cause,
                item.effect,
                cause_ts=item.cause_ts,
                effect_ts=item.effect_ts,
            )
        return model.risks(min_strength=min_strength, limit=limit)


__all__ = [
    "DEFAULT_MAX_OBSERVATIONS",
    "CausalJournal",
    "CausalObservation",
]
