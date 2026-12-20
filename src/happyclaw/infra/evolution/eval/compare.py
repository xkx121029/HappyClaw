"""Regression detection between two evaluation snapshots.

Thresholds live here (and this file is part of the trust root) so a proposal
cannot quietly loosen the bar it is judged against.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any

from happyclaw.infra.evolution.eval.metrics import EvalSnapshot

THRESHOLDS: dict[str, float] = {
    "pass_rate_drop": 0.02,
    "latency_increase": 0.20,
    "token_increase": 0.30,
    "tool_error_increase": 0.05,
}


@dataclass(frozen=True)
class Regression:
    metric: str
    before: float
    after: float
    delta: float
    message: str

    def to_dict(self) -> dict[str, Any]:
        return {
            "metric": self.metric,
            "before": round(self.before, 4),
            "after": round(self.after, 4),
            "delta": round(self.delta, 4),
            "message": self.message,
        }


def compare(
    before: EvalSnapshot,
    after: EvalSnapshot,
    thresholds: dict[str, float] | None = None,
) -> list[Regression]:
    """Return every metric that got meaningfully worse.

    An empty list means "no regression". Snapshots with no tasks are ignored:
    there is nothing to compare, and blocking on missing data would make the
    first run after enabling evaluation impossible.
    """
    limits = dict(THRESHOLDS)
    if thresholds:
        limits.update(thresholds)
    if before.total == 0 or after.total == 0:
        return []

    regressions: list[Regression] = []

    pass_drop = before.pass_rate - after.pass_rate
    if pass_drop > limits["pass_rate_drop"]:
        regressions.append(
            Regression(
                metric="pass_rate",
                before=before.pass_rate,
                after=after.pass_rate,
                delta=-pass_drop,
                message=f"通过率从 {before.pass_rate:.0%} 降到 {after.pass_rate:.0%}",
            )
        )

    if before.p50_latency_ms > 0:
        ratio = after.p50_latency_ms / before.p50_latency_ms - 1
        if ratio > limits["latency_increase"]:
            regressions.append(
                Regression(
                    metric="p50_latency_ms",
                    before=float(before.p50_latency_ms),
                    after=float(after.p50_latency_ms),
                    delta=ratio,
                    message=f"P50 时延上升 {ratio:.0%}",
                )
            )

    if before.tokens > 0:
        ratio = after.tokens / before.tokens - 1
        if ratio > limits["token_increase"]:
            regressions.append(
                Regression(
                    metric="tokens",
                    before=float(before.tokens),
                    after=float(after.tokens),
                    delta=ratio,
                    message=f"token 用量上升 {ratio:.0%}",
                )
            )

    error_delta = after.tool_error_rate - before.tool_error_rate
    if error_delta > limits["tool_error_increase"]:
        regressions.append(
            Regression(
                metric="tool_error_rate",
                before=before.tool_error_rate,
                after=after.tool_error_rate,
                delta=error_delta,
                message=f"工具错误率上升 {error_delta:.0%}",
            )
        )

    return regressions


__all__ = ["THRESHOLDS", "Regression", "compare"]
