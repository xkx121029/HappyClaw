"""Evidence signals derived from failed tasks and rejected proposals."""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any, cast

from happyclaw.infra.evolution.models import GateReport, Proposal
from happyclaw.infra.evolution.signals import collect_signals


@dataclass
class FakeRow:
    agent_id: str
    status: str
    error_text: str | None
    task_text: str
    dispatched_at: int
    updated_at: int


class FakeBaoRepo:
    def __init__(self, rows: list[FakeRow]) -> None:
        self._rows = rows

    def list_for_user(self, user_id: int, limit: int = 50) -> list[FakeRow]:  # noqa: ARG002
        return self._rows[:limit]


def _proposal(*, title: str, status: str, reason: str | None) -> Proposal:
    return Proposal(
        id=title,
        agent_id="main",
        kind="soul",
        target_path="SOUL.md",
        title=title,
        rationale="",
        content="# x\n",
        base_sha256="",
        status=status,
        gate=GateReport(status="pass", issues=()),
        updated_at=1_000,
        rejected_reason=reason,
    )


def test_groups_repeated_failures() -> None:
    rows = [
        FakeRow("main", "failed", "timeout while calling tool", "任务 1", 100, 101),
        FakeRow("main", "failed", "timeout  while calling tool", "任务 2", 200, 201),
        FakeRow("main", "done", None, "任务 3", 300, 301),
        FakeRow("other", "failed", "boom", "任务 4", 400, 401),
    ]
    repo = cast(Any, FakeBaoRepo(rows))

    signals = collect_signals(agent_id="main", bao_repo=repo, user_id=1)

    assert len(signals) == 1
    assert signals[0].source == "bao_failed"
    assert signals[0].count == 2
    assert signals[0].latest_at == 200
    assert "任务失败 2 次" in signals[0].message


def test_rejected_proposals_are_evidence() -> None:
    proposals = [
        _proposal(title="大改人格", status="rejected", reason="不要动人格"),
        _proposal(title="小改人格", status="rejected", reason="不要动人格  "),
        _proposal(title="已应用", status="applied", reason=None),
    ]

    signals = collect_signals(agent_id="main", proposals=proposals)

    assert len(signals) == 1
    assert signals[0].source == "proposal_rejected"
    assert signals[0].count == 2
    assert "你已拒绝同类提案 2 次" in signals[0].message


def test_sorted_by_count_and_limited() -> None:
    rows = [
        FakeRow("main", "failed", "alpha", "t", 10, 10),
        FakeRow("main", "failed", "beta", "t", 20, 20),
        FakeRow("main", "failed", "beta", "t", 21, 21),
        FakeRow("main", "failed", "gamma", "t", 30, 30),
        FakeRow("main", "failed", "gamma", "t", 31, 31),
        FakeRow("main", "failed", "gamma", "t", 32, 32),
    ]
    repo = cast(Any, FakeBaoRepo(rows))

    signals = collect_signals(agent_id="main", bao_repo=repo, user_id=1, limit=2)

    assert [signal.count for signal in signals] == [3, 2]
    assert signals[0].sample == "gamma"


def test_no_evidence_returns_empty() -> None:
    assert collect_signals(agent_id="main") == []
