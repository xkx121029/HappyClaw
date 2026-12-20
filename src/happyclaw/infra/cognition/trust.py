"""Modality reliability learned from evidence instead of assumed.

Fusion used to weigh modalities by a fixed table (text 1.0, image 0.8, file
0.6 …). A table is a guess, and a guess does not improve. A stale observation
that loses a conflict against a newer one is *evidence* that that modality
tends to arrive late: the layer records it, and the modality's share of the
fused context shrinks accordingly.

Two properties keep this honest:

* Only the **loser** of a stale conflict is penalised. The newer observation
  is not automatically trustworthy — it just won on time, so it earns only a
  small recovery (:data:`WIN_BONUS`), never a free pass.
* The factor floors at :data:`MIN_TRUST` and caps at 1.0, so a frequently-late
  modality keeps contributing instead of being silenced, and a modality that
  keeps delivering fresh readings can climb back to its prior.
"""

from __future__ import annotations

import time
from collections.abc import Callable
from typing import Any

from happyclaw.infra.cognition.paths import cognition_root
from happyclaw.infra.cognition.schema import MODALITY_RELIABILITY, Modality
from happyclaw.infra.evolution.storage import JsonStore
from happyclaw.infra.utils.paths import PathLayout

#: A modality is never pushed below this share of its base reliability.
MIN_TRUST = 0.5

#: How much one stale loss costs the modality.
PENALTY = 0.9

#: How much one fresh win restores: trust is two-sided, not a life sentence.
WIN_BONUS = 1.05


class ModalityTrust:
    """Persist per-modality trust and hand factors to the fuser."""

    def __init__(self, paths: PathLayout, *, clock: Callable[[], float] = time.time) -> None:
        self._store = JsonStore(cognition_root(paths) / "fusion")
        self._clock = clock

    def _read(self) -> dict[str, float]:
        payload = self._store.read("trust.json", {})
        return payload if isinstance(payload, dict) else {}

    def _write(self, values: dict[str, float]) -> None:
        self._store.write("trust.json", values)

    def factor(self, modality: Modality) -> float:
        """Effective reliability: base weight times the learned multiplier."""
        base = MODALITY_RELIABILITY.get(modality, 0.5)
        return base * self.base_factor(modality)

    def base_factor(self, modality: Modality) -> float:
        """The raw multiplier, before the base reliability is applied."""
        stored = self._read().get(modality.value)
        if stored is None:
            return 1.0
        return max(0.0, min(1.0, float(stored)))

    def record_stale_loss(self, modality: Modality) -> float:
        """Penalise one modality for losing a staleness conflict."""
        values = self._read()
        current = values.get(modality.value, 1.0)
        updated = max(MIN_TRUST, float(current) * PENALTY)
        if updated == float(current):
            return updated
        values[modality.value] = updated
        self._write(values)
        return updated

    def record_stale_win(self, modality: Modality) -> float:
        """Restore a little trust when a modality delivers the fresher reading."""
        values = self._read()
        current = values.get(modality.value, 1.0)
        updated = min(1.0, float(current) * WIN_BONUS)
        if updated == float(current):
            return updated
        values[modality.value] = updated
        self._write(values)
        return updated

    def values(self) -> dict[str, float]:
        """Raw multipliers for every modality that has been adjusted."""
        return {str(key): float(value) for key, value in self._read().items()}

    def stats(self) -> dict[str, Any]:
        values = self.values()
        return {
            "adjusted": len(values),
            "factors": values,
            "reason": (
                "有模态因过期落败被下调可信度"
                if values
                else "尚未从冲突中学习到模态可信度"
            ),
        }


__all__ = ["MIN_TRUST", "PENALTY", "WIN_BONUS", "ModalityTrust"]
