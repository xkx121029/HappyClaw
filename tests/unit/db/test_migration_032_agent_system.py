"""Schema v32: agent system unification."""

from __future__ import annotations

from pathlib import Path

import pytest

from happyclaw.infra.db.migrate import run_migrations
from happyclaw.infra.db.migrate.agent_system import _ensure_agent_system_schema
from happyclaw.infra.db.pool import SqlitePool
from happyclaw.infra.db.repos.agents import AgentRepo
from happyclaw.infra.db.repos.bao_tasks import BaoTaskRepo
from happyclaw.infra.db.repos.runs import RunRepo
from happyclaw.infra.db.repos.teams import TeamRepo


@pytest.fixture
def db(tmp_path: Path) -> SqlitePool:
    pool = SqlitePool(tmp_path / "happyclaw.db")
    run_migrations(pool)
    return pool


def test_v32_creates_agent_system_tables(db: SqlitePool) -> None:
    with db.connect() as conn:
        version = conn.execute("SELECT version FROM _schema_version").fetchone()[0]
        tables = {
            str(row["name"])
            for row in conn.execute(
                "SELECT name FROM sqlite_master WHERE type = 'table'"
            )
        }
        agent_columns = {
            str(row["name"]) for row in conn.execute("PRAGMA table_info(agents)")
        }
        task_columns = {
            str(row["name"]) for row in conn.execute("PRAGMA table_info(bao_tasks)")
        }
    assert version == 32
    assert {"teams", "team_members", "runs"} <= tables
    assert {"capabilities_json", "visibility", "origin", "bao_scope"} <= agent_columns
    assert {"run_id", "step_role", "step_no"} <= task_columns


def test_legacy_team_converts_in_place(db: SqlitePool) -> None:
    agents = AgentRepo(db)
    agents.create(agent_id="team-legacy", user_id=None, name="旧团队", kind="team")
    _ensure_agent_system_schema(db)
    row = agents.get("team-legacy")
    assert row is not None
    assert row.kind == "bao"
    assert row.bao_scope == "team"
    team = TeamRepo(db).get("team-legacy")
    assert team is not None
    assert team.leader_agent_id == "team-legacy"
    assert team.status == "saved"


def test_bao_task_is_copied_into_runs(db: SqlitePool) -> None:
    tasks = BaoTaskRepo(db)
    task = tasks.create(
        user_id=1,
        agent_id="a1",
        agent_name="A",
        thread_id="t1",
        session_title="",
        project_key="default",
        project_name="",
        task_text="写一份周报",
        route_reason={"code": "ok"},
    )
    _ensure_agent_system_schema(db)
    run = RunRepo(db).get(task.id)
    assert run is not None
    assert run.requirement == "写一份周报"
    assert run.mode == "single"
    assert run.status == "running"


def test_complete_running_mirrors_run_status(db: SqlitePool) -> None:
    runs = RunRepo(db)
    run = runs.create(user_id=1, requirement="实现登录", status="running")
    tasks = BaoTaskRepo(db)
    tasks.create(
        user_id=1,
        agent_id="a1",
        agent_name="A",
        thread_id="t1",
        session_title="",
        project_key="default",
        project_name="",
        task_text="实现登录",
        run_id=run.run_id,
    )
    tasks.complete_running(
        thread_id="t1",
        agent_id="a1",
        status="done",
        result_text="已完成",
    )
    updated = runs.get(run.run_id)
    assert updated is not None
    assert updated.status == "done"
    assert updated.result_text == "已完成"


def test_team_repo_roster_replacement(db: SqlitePool) -> None:
    teams = TeamRepo(db)
    teams.create(
        team_id="team-1",
        user_id=1,
        name="临时团队",
        leader_agent_id="team-1",
        status="ephemeral",
    )
    teams.replace_members("team-1", ["a1", "a2"], roles={"a2": "review"})
    assert teams.member_ids("team-1") == ["a1", "a2"]
    teams.replace_members("team-1", ["a1"])
    assert teams.member_ids("team-1") == ["a1"]
    row = teams.get("team-1")
    assert row is not None
    assert row.status == "ephemeral"
