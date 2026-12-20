"""Confidence calibration: does the stated confidence match what happens?

Every turn that answers with a confidence also makes a prediction. When the
outcome of that task is later observed — an episode is remembered, a plan
finishes — the prediction is resolved. Over many turns the journal answers a
question no benchmark can: *is the confidence honest?*

Two numbers matter:

- **Brier score**: mean squared error of the predicted probability. Lower is
  better; it is the standard proper scoring rule for probabilistic forecasts.
- **Bias**: mean predicted minus observed success rate. Positive means the
  layer is overconfident — it says 0.9 and succeeds 0.6.

Bias drives a shrink factor applied to future confidence, so a layer that keeps
overpromising stops overpromising. The factor only ever shrinks: inflating
confidence on thin evidence would be the same mistake in the other direction.

Storage is one small JSON document — predictions are pruned to the newest
:data:`MAX_RECORDS`, so a read-modify-write per turn stays cheap.
"""

from __future__ import annotations

import time
from collections.abc import Callable
from dataclasses import dataclass
from typing import Any

from happyclaw.infra.cognition.paths import cognition_root
from happyclaw.infra.cognition.vectors import jaccard, tokenize
from happyclaw.infra.evolution.storage import JsonStore
from happyclaw.infra.utils.paths import PathLayout
from happyclaw.infra.utils.ulid import new_ulid

#: Below this many resolved predictions the factor stays 1.0: a couple of
#: unlucky turns must not rewrite how confident the layer is allowed to be.
MIN_SAMPLES = 4

#: Overconfidence smaller than this is noise, not a calibration problem.
MAX_BIAS = 0.15

#: Never shrink confidence below half: the factor corrects a bias, it does not
#: erase the evidence behind an answer.
MIN_FACTOR = 0.5

#: Keep the journal bounded; unresolved predictions are pruned first.
MAX_RECORDS = 200

#: How similar a task must be to the prediction it resolves.
MATCH_THRESHOLD = 0.5


@dataclass(frozen=True)
class Prediction:
    """One stated confidence, and the outcome that later judged it."""

    id: str
    task: str
    predicted: float
    created_at: int
    outcome: bool | None = None
    resolved_at: int = 0

    @property
    def resolved(self) -> bool:
        return self.outcome is not None

    def to_dict(self) -> dict[str, Any]:
        return {
            "id": self.id,
            "task": self.task,
            "predicted": round(self.predicted, 4),
            "created_at": self.created_at,
            "outcome": self.outcome,
            "resolved_at": self.resolved_at,
        }

    @classmethod
    def from_dict(cls, payload: Any) -> Prediction | None:
        if not isinstance(payload, dict):
            return None
        task = str(payload.get("task") or "").strip()
        if not task:
            return None
        outcome = payload.get("outcome")
        return cls(
            id=str(payload.get("id") or ""),
            task=task,
            predicted=max(0.0, min(1.0, float(payload.get("predicted") or 0.0))),
            created_at=int(payload.get("created_at") or 0),
            outcome=bool(outcome) if isinstance(outcome, bool) else None,
            resolved_at=int(payload.get("resolved_at") or 0),
        )


class CalibrationJournal:
    """Record stated confidences and resolve them against real outcomes."""

    def __init__(self, paths: PathLayout, *, clock: Callable[[], float] = time.time) -> None:
        self._store = JsonStore(cognition_root(paths) / "calibration")
        self._clock = clock

    # -- storage ----------------------------------------------------------

    def _raw(self) -> list[Prediction]:
        payload = self._store.read("predictions.json", [])
        if not isinstance(payload, list):
            return []
        return [
            prediction
            for prediction in (Prediction.from_dict(item) for item in payload)
            if prediction is not None
        ]

    def _write(self, records: list[Prediction]) -> None:
        self._store.write(
            "predictions.json", [record.to_dict() for record in records[-MAX_RECORDS:]]
        )

    # -- recording --------------------------------------------------------

    def predict(self, task: str, confidence: float) -> Prediction | None:
        """Remember a stated confidence so a later outcome can judge it."""
        cleaned = (task or "").strip()
        if not cleaned:
            return None
        record = Prediction(
            id=new_ulid(),
            task=cleaned,
            predicted=max(0.0, min(1.0, float(confidence))),
            created_at=int(self._clock()),
        )
        records = self._raw()
        records.append(record)
        self._write(records)
        return record

    def resolve(
        self,
        task: str,
        *,
        success: bool,
        threshold: float = MATCH_THRESHOLD,
    ) -> Prediction | None:
        """Attach an outcome to the newest unresolved prediction for a task.

        Matching is by token overlap, so a remembered episode resolves the
        prediction made for the same task even when the wording differs. A
        prediction is resolved once: replaying the same outcome must not count
        as fresh evidence.
        """
        cleaned = (task or "").strip()
        if not cleaned:
            return None
        tokens = tokenize(cleaned)
        records = self._raw()
        target: int | None = None
        for index in range(len(records) - 1, -1, -1):
            record = records[index]
            if record.resolved:
                continue
            if jaccard(tokens, tokenize(record.task)) < threshold:
                continue
            target = index
            break
        if target is None:
            return None
        resolved = Prediction(
            id=records[target].id,
            task=records[target].task,
            predicted=records[target].predicted,
            created_at=records[target].created_at,
            outcome=bool(success),
            resolved_at=int(self._clock()),
        )
        records[target] = resolved
        self._write(records)
        return resolved

    # -- reading ----------------------------------------------------------

    def records(self, *, limit: int = 50) -> list[Prediction]:
        return self._raw()[-max(int(limit), 1) :]

    def clear(self) -> None:
        """Drop every prediction; used to isolate one evaluation case."""
        self._write([])

    def stats(self) -> dict[str, Any]:
        """Brier score, bias and the shrink factor they imply."""
        resolved = [record for record in self._raw() if record.resolved]
        if not resolved:
            return {
                "samples": 0,
                "brier": None,
                "bias": 0.0,
                "mean_predicted": 0.0,
                "observed_rate": 0.0,
                "factor": 1.0,
                "reason": "还没有已结算的预测，置信度不做校准",
            }
        total = len(resolved)
        mean_predicted = sum(record.predicted for record in resolved) / total
        observed = sum(1 for record in resolved if record.outcome) / total
        brier = (
            sum(
                (record.predicted - (1.0 if record.outcome else 0.0)) ** 2
                for record in resolved
            )
            / total
        )
        bias = mean_predicted - observed
        factor = 1.0
        reason = "置信度与结果基本一致，不做校准"
        if total < MIN_SAMPLES:
            reason = f"已结算预测不足 {MIN_SAMPLES} 条，暂不校准"
        elif bias > MAX_BIAS:
            factor = max(MIN_FACTOR, observed / mean_predicted) if mean_predicted > 0 else MIN_FACTOR
            reason = (
                f"过度自信：平均置信度 {mean_predicted:.2f}，实际成功率 {observed:.2f}，"
                f"后续置信度乘以 {factor:.2f}"
            )
        elif bias < -MAX_BIAS:
            reason = (
                f"偏保守：平均置信度 {mean_predicted:.2f}，实际成功率 {observed:.2f}，"
                "只记录不放大"
            )
        return {
            "samples": total,
            "brier": round(brier, 4),
            "bias": round(bias, 4),
            "mean_predicted": round(mean_predicted, 4),
            "observed_rate": round(observed, 4),
            "factor": round(factor, 4),
            "reason": reason,
        }

    def factor(self) -> float:
        """Multiplier for future confidence; 1.0 until overconfidence is proven."""
        return float(self.stats()["factor"])


__all__ = [
    "MAX_BIAS",
    "MAX_RECORDS",
    "MIN_FACTOR",
    "MIN_SAMPLES",
    "CalibrationJournal",
    "Prediction",
]
