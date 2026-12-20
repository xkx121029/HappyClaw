"""Unified run ledger.

One row per user requirement. A single-expert run links to one ``bao_tasks``
row; a team run links to the team leader's dispatch and carries the plan.
"""

from __future__ import annotations

import json
import time
from collections.abc import Iterable
from dataclasses import dataclass
from typing import Any

from happyclaw.infra.db.pool import DatabasePool
from happyclaw.infra.db.repos._base import DbRow
from happyclaw.infra.utils.ulid import new_ulid

RUN_STATUSES = frozenset(
    {"planning", "running", "awaiting", "done", "failed", "archived"}
)
TERMINAL_RUN_STATUSES = frozenset({"done", "failed", "archived"})
RESULT_MAX_CHARS = 4000
MAX_RUNS_PER_USER = 200
MAX_RUN_AGE_DAYS = 30


def _clip(value: str | None, limit: int = RESULT_MAX_CHARS) -> str | None:
    if value is None:
        return None
    text = value.strip()
    if not text:
        return None
    return text if len(text) <= limit else f"{text[:limit]}…"


def _json_or_empty(value: Any) -> str:
    if not isinstance(value, dict) or not value:
        return "{}"
    try:
        return json.dumps(value, ensure_ascii=False, separators=(",", ":"))
    except (TypeError, ValueError):
        return "{}"


@dataclass(frozen=True)
class RunRow:
    run_id: str
    user_id: int
    scope: str
    project_id: str | None
    requirement: str
    mode: str
    plan_json: str
    team_id: str | None
    status: str
    result_text: str | None
    error_text: str | None
    created_at: int
    updated_at: int
    completed_at: int | None
    acknowledged_at: int | None

    @classmethod
    def from_row(cls, row: DbRow) -> RunRow:
        return cls(
            run_id=str(row["run_id"]),
            user_id=int(row["user_id"]),
            scope=str(row["scope"] or "global"),
            project_id=str(row["project_id"]) if row["project_id"] else None,
            requirement=str(row["requirement"] or ""),
            mode=str(row["mode"] or "single"),
            plan_json=str(row["plan_json"] or "{}"),
            team_id=str(row["team_id"]) if row["team_id"] else None,
            status=str(row["status"] or "planning"),
            result_text=row["result_text"],
            error_text=row["error_text"],
            created_at=int(row["created_at"]),
            updated_at=int(row["updated_at"]),
            completed_at=int(row["completed_at"]) if row["completed_at"] is not None else None,
            acknowledged_at=(
                int(row["acknowledged_at"]) if row["acknowledged_at"] is not None else None
            ),
        )

    def to_dict(self) -> dict[str, Any]:
        try:
            plan = json.loads(self.plan_json)
        except (TypeError, ValueError):
            plan = {}
        return {
            "run_id": self.run_id,
            "user_id": self.user_id,
            "scope": self.scope,
            "project_id": self.project_id,
            "requirement": self.requirement,
            "mode": self.mode,
            "plan": plan if isinstance(plan, dict) else {},
            "team_id": self.team_id,
            "status": self.status,
            "result_text": self.result_text,
            "error_text": self.error_text,
            "created_at": self.created_at,
            "updated_at": self.updated_at,
            "completed_at": self.completed_at,
            "acknowledged_at": self.acknowledged_at,
        }


class RunRepo:
    def __init__(self, db: DatabasePool) -> None:
        self._db = db

    def create(
        self,
        *,
        user_id: int,
        requirement: str,
        scope: str = "global",
        project_id: str | None = None,
        mode: str = "single",
        plan: dict[str, Any] | None = None,
        team_id: str | None = None,
        status: str = "planning",
        run_id: str | None = None,
        now: int | None = None,
    ) -> RunRow:
        ts = int(now if now is not None else time.time())
        rid = run_id or new_ulid()
        state = status if status in RUN_STATUSES else "planning"
        with self._db.transaction() as conn:
            conn.execute(
                "INSERT INTO runs("
                "run_id, user_id, scope, project_id, requirement, mode, plan_json, "
                "team_id, status, created_at, updated_at"
                ") VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                (
                    rid,
                    user_id,
                    scope,
                    project_id,
                    requirement,
                    mode,
                    _json_or_empty(plan),
                    team_id,
                    state,
                    ts,
                    ts,
                ),
            )
        self.prune(user_id)
        row = self.get(rid)
        if row is None:  # pragma: no cover - insert just succeeded
            raise RuntimeError("run insert disappeared")
        return row

    def get(self, run_id: str) -> RunRow | None:
        with self._db.connect() as conn:
            row = conn.execute(
                "SELECT * FROM runs WHERE run_id = ?", (run_id,)
            ).fetchone()
        return RunRow.from_row(row) if row is not None else None

    def list_for_user(self, user_id: int, limit: int = 50) -> list[RunRow]:
        with self._db.connect() as conn:
            rows = conn.execute(
                "SELECT * FROM runs WHERE user_id = ? "
                "ORDER BY created_at DESC, run_id DESC LIMIT ?",
                (user_id, max(int(limit), 1)),
            ).fetchall()
        return [RunRow.from_row(row) for row in rows]

    def attach_team(
        self,
        run_id: str,
        team_id: str,
        *,
        now: int | None = None,
    ) -> RunRow | None:
        ts = int(now if now is not None else time.time())
        with self._db.transaction() as conn:
            conn.execute(
                "UPDATE runs SET team_id = ?, updated_at = ? WHERE run_id = ?",
                (team_id, ts, run_id),
            )
        return self.get(run_id)

    def update_status(
        self,
        run_id: str,
        status: str,
        *,
        result_text: str | None = None,
        error_text: str | None = None,
        now: int | None = None,
    ) -> RunRow | None:
        if status not in RUN_STATUSES:
            raise ValueError(f"invalid run status: {status}")
        ts = int(now if now is not None else time.time())
        completed = ts if status in TERMINAL_RUN_STATUSES else None
        with self._db.transaction() as conn:
            conn.execute(
                "UPDATE runs SET status = ?, result_text = ?, error_text = ?, "
                "updated_at = ?, completed_at = ? WHERE run_id = ?",
                (status, _clip(result_text), _clip(error_text), ts, completed, run_id),
            )
        return self.get(run_id)

    def complete_for_task(
        self,
        *,
        thread_id: str,
        agent_id: str,
        status: str,
        result_text: str | None = None,
        error_text: str | None = None,
        now: int | None = None,
    ) -> int:
        """Mirror a dispatch completion onto every run linked to that task."""
        if status not in RUN_STATUSES:
            return 0
        ts = int(now if now is not None else time.time())
        completed = ts if status in TERMINAL_RUN_STATUSES else None
        with self._db.transaction() as conn:
            cursor = conn.execute(
                "UPDATE runs SET status = ?, result_text = ?, error_text = ?, "
                "updated_at = ?, completed_at = ? "
                "WHERE run_id IN ("
                "SELECT run_id FROM bao_tasks "
                "WHERE thread_id = ? AND agent_id = ? AND run_id IS NOT NULL"
                ") AND status NOT IN ('done', 'failed', 'archived')",
                (
                    status,
                    _clip(result_text),
                    _clip(error_text),
                    ts,
                    completed,
                    thread_id,
                    agent_id,
                ),
            )
        return int(cursor.rowcount or 0)

    def acknowledge(
        self,
        user_id: int,
        run_ids: Iterable[str],
        *,
        now: int | None = None,
    ) -> int:
        ids = [str(run_id) for run_id in run_ids if run_id]
        if not ids:
            return 0
        ts = int(now if now is not None else time.time())
        placeholders = ",".join("?" for _ in ids)
        with self._db.transaction() as conn:
            cursor = conn.execute(
                f"UPDATE runs SET acknowledged_at = ? "  # noqa: S608 - placeholders only
                f"WHERE user_id = ? AND run_id IN ({placeholders}) "
                "AND status IN ('done', 'failed') AND acknowledged_at IS NULL",
                (ts, user_id, *ids),
            )
        return int(cursor.rowcount or 0)

    def count_unread(self, user_id: int) -> int:
        with self._db.connect() as conn:
            row = conn.execute(
                "SELECT COUNT(*) FROM runs WHERE user_id = ? "
                "AND status IN ('done', 'failed') AND acknowledged_at IS NULL",
                (user_id,),
            ).fetchone()
        return int(row[0]) if row is not None else 0

    def prune(self, user_id: int, *, now: int | None = None) -> int:
        """Remove old acknowledged terminal runs; never touch work in flight."""
        ts = int(now if now is not None else time.time())
        cutoff = ts - MAX_RUN_AGE_DAYS * 86400
        deleted = 0
        with self._db.transaction() as conn:
            cursor = conn.execute(
                "DELETE FROM runs WHERE user_id = ? "
                "AND status IN ('done', 'failed', 'archived') "
                "AND acknowledged_at IS NOT NULL AND created_at < ?",
                (user_id, cutoff),
            )
            deleted += int(cursor.rowcount or 0)
            rows = conn.execute(
                "SELECT run_id FROM runs WHERE user_id = ? "
                "AND status IN ('done', 'failed', 'archived') "
                "AND acknowledged_at IS NOT NULL "
                "ORDER BY created_at DESC, run_id DESC",
                (user_id,),
            ).fetchall()
            extra = [str(row["run_id"]) for row in rows[MAX_RUNS_PER_USER:]]
            for start in range(0, len(extra), 100):
                chunk = extra[start : start + 100]
                placeholders = ",".join("?" for _ in chunk)
                cursor = conn.execute(
                    f"DELETE FROM runs WHERE user_id = ? "  # noqa: S608
                    f"AND run_id IN ({placeholders})",
                    (user_id, *chunk),
                )
                deleted += int(cursor.rowcount or 0)
        return deleted

    def reconcile_interrupted(
        self,
        *,
        user_id: int,
        active_thread_ids: Iterable[str],
        now: int | None = None,
        grace_seconds: int = 30,
    ) -> int:
        """Fail runs whose linked dispatch can no longer be alive."""
        ts = int(now if now is not None else time.time())
        cutoff = ts - max(int(grace_seconds), 0)
        active = [str(thread_id) for thread_id in active_thread_ids if thread_id]
        sql = (
            "UPDATE runs SET status = 'failed', "
            "error_text = 'server restarted or turn lost', updated_at = ?, "
            "completed_at = ? WHERE user_id = ? AND status = 'running' "
            "AND created_at < ?"
        )
        params: list[Any] = [ts, ts, user_id, cutoff]
        if active:
            placeholders = ",".join("?" for _ in active)
            sql += (
                " AND run_id NOT IN ("
                "SELECT run_id FROM bao_tasks WHERE thread_id IN "
                f"({placeholders}) AND run_id IS NOT NULL)"
            )  # noqa: S608 - placeholders only
            params.extend(active)
        with self._db.transaction() as conn:
            cursor = conn.execute(sql, tuple(params))
        return int(cursor.rowcount or 0)


__all__ = [
    "MAX_RUNS_PER_USER",
    "MAX_RUN_AGE_DAYS",
    "RESULT_MAX_CHARS",
    "RUN_STATUSES",
    "RunRepo",
    "RunRow",
    "TERMINAL_RUN_STATUSES",
]
