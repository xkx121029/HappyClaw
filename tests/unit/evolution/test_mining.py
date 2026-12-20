"""Mining: issue queue dedupe and signal scoring."""

from __future__ import annotations

from types import SimpleNamespace
from typing import Any

from happyclaw.infra.evolution.eval.metrics import EvalSnapshot, TaskResult
from happyclaw.infra.evolution.mining import IssueQueue, SignalMiner
from happyclaw.infra.evolution.models import GateReport, Proposal
from happyclaw.infra.utils.paths import PathLayout


def _proposal(**overrides: Any) -> Proposal:
    data: dict[str, Any] = {
        "id": "p1",
        "agent_id": "main",
        "kind": "soul",
        "target_path": "SOUL.md",
        "title": "t",
        "rationale": "",
        "content": "# x\n",
        "base_sha256": "",
        "status": "rejected",
        "gate": GateReport(status="pass"),
        "evidence": {},
        "versions": [],
        "created_at": 1,
        "updated_at": 1,
        "applied_at": None,
        "rejected_reason": "太激进",
    }
    data.update(overrides)
    return Proposal(**data)


def _snapshot(**overrides: Any) -> EvalSnapshot:
    data: dict[str, Any] = {
        "suite_id": "default",
        "agent_id": "main",
        "version": "v1",
        "results": [TaskResult(task_id="a", ok=False, latency_ms=10, tokens=1)],
        "created_at": 1,
    }
    data.update(overrides)
    return EvalSnapshot.build(**data)


def test_queue_add_dedupe_and_transitions(tmp_path) -> None:
    queue = IssueQueue(PathLayout(tmp_path / "home"))
    first = queue.add(
        agent_id="main",
        target_path="SOUL.md",
        kind="soul",
        title="任务失败 3 次：timeout",
        evidence={"source": "bao_failed"},
        score=3.0,
        now=100,
    )
    assert first is not None

    duplicate = queue.add(
        agent_id="main",
        target_path="SOUL.md",
        kind="soul",
        title="任务失败 3 次：timeout",
        evidence={"source": "bao_failed"},
        score=3.0,
        now=200,
    )
    assert duplicate is None

    other = queue.add(
        agent_id="main",
        target_path="MEMORY.md",
        kind="memory",
        title="任务失败 3 次：timeout",
        evidence={"source": "bao_failed"},
        score=2.0,
        now=200,
    )
    assert other is not None

    assert queue.claim(first.id).status == "claimed"
    assert queue.dismiss(other.id).status == "dismissed"
    assert [item.id for item in queue.list(agent_id="main", status="claimed")] == [first.id]


def test_miner_from_rejected_and_eval(tmp_path) -> None:
    miner = SignalMiner(
        proposals=[
            _proposal(id="p1"),
            _proposal(id="p2"),
            _proposal(id="p3", status="applied"),
        ],
        eval_snapshots=[_snapshot()],
        clock=lambda: 1000,
    )
    candidates = miner.mine(agent_id="main")
    sources = {item["evidence"]["source"] for item in candidates}
    assert sources == {"proposal_rejected", "eval_low_score"}
    rejected = next(item for item in candidates if item["evidence"]["source"] == "proposal_rejected")
    assert rejected["evidence"]["count"] == 2
    assert rejected["target_path"] == "SOUL.md"


def test_miner_from_failed_tasks(tmp_path) -> None:
    rows = [
        SimpleNamespace(
            agent_id="main",
            status="failed",
            error_text="timeout calling tool",
            task_text="",
            dispatched_at=900,
            updated_at=900,
        ),
        SimpleNamespace(
            agent_id="main",
            status="failed",
            error_text="timeout calling tool",
            task_text="",
            dispatched_at=950,
            updated_at=950,
        ),
        SimpleNamespace(
            agent_id="other",
            status="failed",
            error_text="ignored",
            task_text="",
            dispatched_at=950,
            updated_at=950,
        ),
    ]
    repo = SimpleNamespace(list_for_user=lambda user_id, limit: rows)
    miner = SignalMiner(bao_repo=repo, clock=lambda: 1000)
    candidates = miner.mine(agent_id="main", user_id=1)
    assert len(candidates) == 1
    assert candidates[0]["evidence"]["count"] == 2
    assert candidates[0]["evidence"]["source"] == "bao_failed"


def test_miner_from_stale_bao_evaluations(tmp_path) -> None:
    rows = [
        SimpleNamespace(
            agent_id="main",
            status="done",
            eval_status="done_stuck",
            error_text="",
            task_text="整理本周日程",
            dispatched_at=900,
            updated_at=950,
        ),
        SimpleNamespace(
            agent_id="main",
            status="done",
            eval_status="ok",
            error_text="",
            task_text="忽略",
            dispatched_at=950,
            updated_at=950,
        ),
    ]
    repo = SimpleNamespace(list_for_user=lambda user_id, limit: rows)
    candidates = SignalMiner(bao_repo=repo, clock=lambda: 1000).mine(
        agent_id="main", user_id=1
    )
    assert len(candidates) == 1
    assert candidates[0]["evidence"]["source"] == "eval_low_score"
    assert candidates[0]["evidence"]["eval_status"] == "done_stuck"
    assert candidates[0]["target_path"] == "SOUL.md"


def test_miner_from_hitl_denials_and_user_corrections(tmp_path) -> None:
    rows = [
        SimpleNamespace(
            agent_id="main",
            status="done",
            eval_status=None,
            error_text="",
            task_text="整理本周日程",
            dispatched_at=900,
            updated_at=950,
            followup_count=2,
        )
    ]
    repo = SimpleNamespace(list_for_user=lambda user_id, limit: rows)
    audit_rows = [
        SimpleNamespace(target="main", ts=980, payload='{"tools": ["execute"]}'),
        SimpleNamespace(target="main", ts=990, payload='{"tools": ["execute"]}'),
        SimpleNamespace(target="other", ts=990, payload='{"tools": ["execute"]}'),
    ]
    audit = SimpleNamespace(query=lambda **kwargs: audit_rows)

    candidates = SignalMiner(bao_repo=repo, audit_repo=audit, clock=lambda: 1000).mine(
        agent_id="main", user_id=1
    )
    sources = {item["evidence"]["source"] for item in candidates}
    assert sources == {"user_correction", "hitl_denied"}

    denied = next(item for item in candidates if item["evidence"]["source"] == "hitl_denied")
    assert denied["evidence"]["count"] == 2
    assert denied["evidence"]["tool"] == "execute"
    assert denied["target_path"] == "AGENTS.md"

    correction = next(
        item for item in candidates if item["evidence"]["source"] == "user_correction"
    )
    assert correction["evidence"]["count"] == 2
    assert correction["target_path"] == "SOUL.md"
