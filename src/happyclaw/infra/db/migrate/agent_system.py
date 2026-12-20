"""Agent system unification schema (v32).

Converges the old ``expert | team`` identity model into ``expert | bao`` and
adds the runtime composition tables:

- ``teams`` / ``team_members``: a team is a Bao instance plus members.
- ``runs``: one record per user requirement, single or team.
- ``agents.capabilities_json``: the capability registry used by Bao's planner.
- ``bao_tasks.run_id``: links a dispatch ledger row to its run.

The migration is idempotent: every step can run again after a partial upgrade.
"""

from __future__ import annotations

from happyclaw.infra.db.migrate.introspect import _ensure_column, _table_exists
from happyclaw.infra.db.pool import DatabasePool

_DEFAULT_CAPABILITIES = (
    '{"domains":[],"tools":[],"skills":[],"model_tier":"standard","io":{}}'
)


def _create_teams_tables(db: DatabasePool) -> None:
    with db.connect() as conn:
        conn.execute(
            "CREATE TABLE IF NOT EXISTS teams ("
            "team_id TEXT PRIMARY KEY, "
            "user_id INTEGER NOT NULL, "
            "name TEXT NOT NULL DEFAULT '', "
            "leader_agent_id TEXT NOT NULL, "
            "status TEXT NOT NULL DEFAULT 'saved', "
            "origin_run_id TEXT, "
            "created_at INTEGER NOT NULL, "
            "updated_at INTEGER NOT NULL, "
            "archived_at INTEGER)"
        )
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_teams_user_status "
            "ON teams (user_id, status, updated_at DESC)"
        )
        conn.execute(
            "CREATE TABLE IF NOT EXISTS team_members ("
            "team_id TEXT NOT NULL, "
            "agent_id TEXT NOT NULL, "
            "role TEXT NOT NULL DEFAULT 'member', "
            "joined_at INTEGER NOT NULL, "
            "left_at INTEGER, "
            "PRIMARY KEY (team_id, agent_id))"
        )
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_team_members_agent "
            "ON team_members (agent_id)"
        )


def _create_runs_table(db: DatabasePool) -> None:
    with db.connect() as conn:
        conn.execute(
            "CREATE TABLE IF NOT EXISTS runs ("
            "run_id TEXT PRIMARY KEY, "
            "user_id INTEGER NOT NULL, "
            "scope TEXT NOT NULL DEFAULT 'global', "
            "project_id TEXT, "
            "requirement TEXT NOT NULL, "
            "mode TEXT NOT NULL DEFAULT 'single', "
            "plan_json TEXT NOT NULL DEFAULT '{}', "
            "team_id TEXT, "
            "status TEXT NOT NULL DEFAULT 'planning', "
            "result_text TEXT, "
            "error_text TEXT, "
            "created_at INTEGER NOT NULL, "
            "updated_at INTEGER NOT NULL, "
            "completed_at INTEGER, "
            "acknowledged_at INTEGER)"
        )
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_runs_user_created "
            "ON runs (user_id, created_at DESC)"
        )
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_runs_team ON runs (team_id)"
        )


def _migrate_team_rows(db: DatabasePool) -> None:
    """Convert legacy ``kind=team`` hosts into Bao team instances in place."""
    if not _table_exists(db, "agents"):
        return
    with db.connect() as conn:
        conn.execute(
            "UPDATE agents SET kind = 'bao', bao_scope = 'team' "
            "WHERE kind = 'team'"
        )
        conn.execute(
            "INSERT INTO teams("
            "team_id, user_id, name, leader_agent_id, status, created_at, updated_at"
            ") SELECT agent_id, COALESCE(user_id, 0), name, agent_id, 'saved', "
            "created_at, updated_at FROM agents "
            "WHERE kind = 'bao' AND bao_scope = 'team' "
            "AND NOT EXISTS (SELECT 1 FROM teams t WHERE t.team_id = agents.agent_id)"
        )


def _migrate_bao_tasks_to_runs(db: DatabasePool) -> None:
    """Copy the dispatch ledger into runs and link each task to its run."""
    if not _table_exists(db, "bao_tasks"):
        return
    with db.connect() as conn:
        conn.execute(
            "INSERT INTO runs("
            "run_id, user_id, scope, project_id, requirement, mode, plan_json, "
            "team_id, status, result_text, error_text, created_at, updated_at, "
            "completed_at, acknowledged_at"
            ") SELECT id, user_id, 'global', NULL, task_text, 'single', "
            "route_reason_json, NULL, "
            "CASE status "
            "WHEN 'running' THEN 'running' "
            "WHEN 'awaiting' THEN 'awaiting' "
            "WHEN 'done' THEN 'done' "
            "WHEN 'failed' THEN 'failed' "
            "ELSE 'running' END, "
            "result_text, error_text, created_at, updated_at, completed_at, "
            "acknowledged_at FROM bao_tasks "
            "WHERE NOT EXISTS (SELECT 1 FROM runs r WHERE r.run_id = bao_tasks.id)"
        )
        conn.execute("UPDATE bao_tasks SET run_id = id WHERE run_id IS NULL")


def _backfill_capabilities(db: DatabasePool) -> None:
    if not _table_exists(db, "agents"):
        return
    with db.connect() as conn:
        conn.execute(
            "UPDATE agents SET capabilities_json = ? WHERE capabilities_json IS NULL",
            (_DEFAULT_CAPABILITIES,),
        )


def _ensure_agent_system_schema(db: DatabasePool) -> None:
    """v32: capabilities, teams, runs, and the Bao identity migration."""
    if _table_exists(db, "agents"):
        _ensure_column(db, "agents", "capabilities_json", "TEXT")
        _ensure_column(db, "agents", "visibility", "TEXT NOT NULL DEFAULT 'library'")
        _ensure_column(db, "agents", "origin", "TEXT NOT NULL DEFAULT 'manual'")
        _ensure_column(db, "agents", "bao_scope", "TEXT")
    if _table_exists(db, "bao_tasks"):
        _ensure_column(db, "bao_tasks", "run_id", "TEXT")
        _ensure_column(db, "bao_tasks", "step_role", "TEXT")
        _ensure_column(db, "bao_tasks", "step_no", "INTEGER")
    _create_teams_tables(db)
    _create_runs_table(db)
    _migrate_team_rows(db)
    _migrate_bao_tasks_to_runs(db)
    _backfill_capabilities(db)


__all__ = ["_ensure_agent_system_schema"]
