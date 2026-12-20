"""Generated-expert promotion and demotion rules."""

from __future__ import annotations

import time
from pathlib import Path

import pytest

from happyclaw.infra.agents.promotion import scan_demotions, scan_promotions
from happyclaw.infra.db.migrate import run_migrations
from happyclaw.infra.db.pool import SqlitePool
from happyclaw.infra.db.repos.agents import AgentRepo
from happyclaw.infra.db.repos.bao_tasks import BaoTaskRepo


@pytest.fixture
def db(tmp_path: Path) -> SqlitePool:
    pool = SqlitePool(tmp_path / "happyclaw.db")
    run_migrations(pool)
    return pool


def _generated(db: SqlitePool, agent_id: str = "gen-1") -> None:
    AgentRepo(db).create(
        agent_id=agent_id,
        user_id=None,
        name="临时专家",
        kind="expert",
        visibility="run",
        origin="generated",
    )


def _task(db: SqlitePool, agent_id: str, run_id: str, status: str, at: int) -> None:
    tasks = BaoTaskRepo(db)
    task = tasks.create(
        user_id=1,
        agent_id=agent_id,
        agent_name="临时专家",
        thread_id=f"t-{run_id}",
        session_title="",
        project_key="default",
        project_name="",
        task_text="任务",
        run_id=run_id,
        dispatched_at=at,
    )
    if status != "running":
        tasks.complete_running(
            thread_id=task.thread_id,
            agent_id=agent_id,
            status=status,
            result_text="ok" if status == "done" else None,
            error_text=None if status == "done" else "failed",
            now=at + 1,
        )


def test_promotes_after_three_successful_runs(db: SqlitePool) -> None:
    _generated(db)
    now = int(time.time())
    for index in range(3):
        _task(db, "gen-1", f"run-{index}", "done", now - index * 60)
    promoted = scan_promotions(db, now=now)
    assert promoted == ["gen-1"]
    row = AgentRepo(db).get("gen-1")
    assert row is not None
    assert row.visibility == "library"
    assert row.origin == "promoted"


def test_does_not_promote_below_success_rate(db: SqlitePool) -> None:
    _generated(db)
    now = int(time.time())
    _task(db, "gen-1", "run-1", "done", now - 60)
    _task(db, "gen-1", "run-2", "done", now - 120)
    _task(db, "gen-1", "run-3", "failed", now - 180)
    assert scan_promotions(db, now=now) == []
    row = AgentRepo(db).get("gen-1")
    assert row is not None
    assert row.visibility == "run"


def test_demotes_after_long_idle(db: SqlitePool) -> None:
    _generated(db)
    now = int(time.time())
    for index in range(3):
        _task(db, "gen-1", f"run-{index}", "done", now - index * 60)
    scan_promotions(db, now=now)
    later = now + 91 * 86400
    demoted = scan_demotions(db, now=later)
    assert demoted == ["gen-1"]
    row = AgentRepo(db).get("gen-1")
    assert row is not None
    assert row.visibility == "run"
    assert row.origin == "generated"
