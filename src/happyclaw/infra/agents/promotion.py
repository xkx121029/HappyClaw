"""Generated-expert promotion and demotion.

A generated expert starts ``visibility='run'`` so it never pollutes the library.
When it proves useful — at least three runs in 30 days with an 80% success rate —
it is promoted to the library. A promoted expert that goes unused for 90 days is
demoted back to run scope instead of being deleted.
"""

from __future__ import annotations

import time
from typing import Any

from happyclaw.infra.db.pool import DatabasePool

MIN_RUNS = 3
MIN_SUCCESS_RATE = 0.8
PROMOTION_WINDOW_DAYS = 30
DEMOTION_IDLE_DAYS = 90


def _usage(
    db: DatabasePool,
    agent_id: str,
    *,
    since: int,
) -> tuple[int, int]:
    """Return ``(distinct_runs, successful_runs)`` for one generated expert."""
    with db.connect() as conn:
        row = conn.execute(
            "SELECT COUNT(DISTINCT COALESCE(run_id, id)) AS runs, "
            "SUM(CASE WHEN status = 'done' THEN 1 ELSE 0 END) AS done "
            "FROM bao_tasks WHERE agent_id = ? AND dispatched_at >= ?",
            (agent_id, since),
        ).fetchone()
    if row is None:
        return 0, 0
    return int(row["runs"] or 0), int(row["done"] or 0)


def scan_promotions(
    db: DatabasePool,
    *,
    user_id: int | None = None,
    now: int | None = None,
    min_runs: int = MIN_RUNS,
    min_success_rate: float = MIN_SUCCESS_RATE,
    window_days: int = PROMOTION_WINDOW_DAYS,
) -> list[str]:
    """Promote generated experts that meet the usage threshold."""
    ts = int(now if now is not None else time.time())
    since = ts - max(int(window_days), 1) * 86400
    sql = "SELECT agent_id FROM agents WHERE origin = 'generated' AND visibility = 'run'"
    params: list[Any] = []
    if user_id is not None:
        sql += " AND user_id = ?"
        params.append(user_id)
    with db.connect() as conn:
        rows = conn.execute(sql, tuple(params)).fetchall()
    promoted: list[str] = []
    for row in rows:
        agent_id = str(row["agent_id"])
        runs, done = _usage(db, agent_id, since=since)
        if runs < min_runs:
            continue
        if runs and (done / runs) < min_success_rate:
            continue
        with db.transaction() as conn:
            conn.execute(
                "UPDATE agents SET visibility = 'library', origin = 'promoted', "
                "updated_at = ? WHERE agent_id = ?",
                (ts, agent_id),
            )
        promoted.append(agent_id)
    return promoted


def scan_demotions(
    db: DatabasePool,
    *,
    user_id: int | None = None,
    now: int | None = None,
    idle_days: int = DEMOTION_IDLE_DAYS,
) -> list[str]:
    """Demote promoted experts that have been unused for a long time."""
    ts = int(now if now is not None else time.time())
    cutoff = ts - max(int(idle_days), 1) * 86400
    sql = "SELECT agent_id FROM agents WHERE origin = 'promoted' AND visibility = 'library'"
    params: list[Any] = []
    if user_id is not None:
        sql += " AND user_id = ?"
        params.append(user_id)
    with db.connect() as conn:
        rows = conn.execute(sql, tuple(params)).fetchall()
    demoted: list[str] = []
    for row in rows:
        agent_id = str(row["agent_id"])
        with db.connect() as conn:
            last = conn.execute(
                "SELECT MAX(dispatched_at) AS last FROM bao_tasks WHERE agent_id = ?",
                (agent_id,),
            ).fetchone()
        last_used = int(last["last"] or 0) if last is not None else 0
        if last_used >= cutoff:
            continue
        with db.transaction() as conn:
            conn.execute(
                "UPDATE agents SET visibility = 'run', origin = 'generated', "
                "updated_at = ? WHERE agent_id = ?",
                (ts, agent_id),
            )
        demoted.append(agent_id)
    return demoted


def set_visibility(
    db: DatabasePool,
    agent_id: str,
    *,
    visibility: str,
    origin: str,
    now: int | None = None,
) -> None:
    ts = int(now if now is not None else time.time())
    with db.transaction() as conn:
        conn.execute(
            "UPDATE agents SET visibility = ?, origin = ?, updated_at = ? "
            "WHERE agent_id = ?",
            (visibility, origin, ts, agent_id),
        )


__all__ = [
    "DEMOTION_IDLE_DAYS",
    "MIN_RUNS",
    "MIN_SUCCESS_RATE",
    "PROMOTION_WINDOW_DAYS",
    "scan_demotions",
    "scan_promotions",
    "set_visibility",
]
