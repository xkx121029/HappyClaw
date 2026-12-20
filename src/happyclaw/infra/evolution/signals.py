"""Evidence signals that seed self-evolution proposals.

Two cheap, local sources are aggregated: failed Bao tasks for the expert and
proposals the user already rejected. Both are evidence of a real, observed
problem, so a proposal built from them is grounded rather than speculative.
"""

from __future__ import annotations

import re
from dataclasses import dataclass
from typing import TYPE_CHECKING, Any

if TYPE_CHECKING:
    from happyclaw.infra.db.repos.bao_tasks import BaoTaskRepo
    from happyclaw.infra.evolution.models import Proposal

MAX_SAMPLE = 160
MAX_SIGNALS = 10
_SCAN_LIMIT = 200
_WHITESPACE = re.compile(r"\s+")


@dataclass(frozen=True)
class Signal:
    source: str
    count: int
    latest_at: int
    sample: str
    message: str

    def to_dict(self) -> dict[str, Any]:
        return {
            "source": self.source,
            "count": self.count,
            "latest_at": self.latest_at,
            "sample": self.sample,
            "message": self.message,
        }


def _key(text: str) -> str:
    """Group near-identical messages: collapse whitespace and clip the head."""
    return _WHITESPACE.sub(" ", (text or "").strip())[:60].lower()


def _clip(text: str) -> str:
    value = _WHITESPACE.sub(" ", (text or "").strip())
    return value if len(value) <= MAX_SAMPLE else value[:MAX_SAMPLE] + "…"


def collect_signals(
    *,
    agent_id: str,
    bao_repo: BaoTaskRepo | None = None,
    user_id: int | None = None,
    proposals: list[Proposal] | None = None,
    limit: int = MAX_SIGNALS,
) -> list[Signal]:
    """Return the strongest repeatable problems for one expert, newest first."""
    buckets: dict[tuple[str, str], list[tuple[int, str]]] = {}

    if bao_repo is not None and user_id is not None:
        for row in bao_repo.list_for_user(user_id, limit=_SCAN_LIMIT):
            if row.agent_id != agent_id or row.status != "failed":
                continue
            detail = row.error_text or row.task_text
            buckets.setdefault(("bao_failed", _key(detail)), []).append(
                (row.dispatched_at or row.updated_at, detail)
            )

    for proposal in proposals or ():
        if proposal.agent_id != agent_id or proposal.status != "rejected":
            continue
        reason = proposal.rejected_reason or proposal.target_path
        buckets.setdefault(("proposal_rejected", _key(reason)), []).append(
            (proposal.updated_at, f"{proposal.title}（{proposal.target_path}）")
        )

    signals: list[Signal] = []
    for (source, _), entries in buckets.items():
        entries.sort(key=lambda item: item[0], reverse=True)
        latest_at, sample = entries[0]
        prefix = "任务失败" if source == "bao_failed" else "你已拒绝同类提案"
        signals.append(
            Signal(
                source=source,
                count=len(entries),
                latest_at=int(latest_at or 0),
                sample=_clip(sample),
                message=f"{prefix} {len(entries)} 次：{_clip(sample)}",
            )
        )
    signals.sort(key=lambda item: (item.count, item.latest_at), reverse=True)
    return signals[: max(int(limit), 1)]


__all__ = ["MAX_SIGNALS", "Signal", "collect_signals"]
