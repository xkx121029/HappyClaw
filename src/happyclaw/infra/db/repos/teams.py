"""Team composition persistence.

A team is a Bao instance (``leader_agent_id``) plus a roster. The legacy
``agents.kind=team`` host is migrated in place to ``kind=bao`` with
``bao_scope=team``; this table is the new source of truth for team metadata.
"""

from __future__ import annotations

import time
from collections.abc import Iterable
from dataclasses import dataclass
from typing import Any

from happyclaw.infra.db.pool import DatabasePool
from happyclaw.infra.db.repos._base import DbRow

TEAM_STATUSES = frozenset({"ephemeral", "saved", "archived"})


@dataclass(frozen=True)
class TeamRow:
    team_id: str
    user_id: int
    name: str
    leader_agent_id: str
    status: str
    origin_run_id: str | None
    created_at: int
    updated_at: int
    archived_at: int | None

    @classmethod
    def from_row(cls, row: DbRow) -> TeamRow:
        return cls(
            team_id=str(row["team_id"]),
            user_id=int(row["user_id"]),
            name=str(row["name"] or ""),
            leader_agent_id=str(row["leader_agent_id"]),
            status=str(row["status"] or "saved"),
            origin_run_id=str(row["origin_run_id"]) if row["origin_run_id"] else None,
            created_at=int(row["created_at"]),
            updated_at=int(row["updated_at"]),
            archived_at=int(row["archived_at"]) if row["archived_at"] is not None else None,
        )

    def to_dict(self) -> dict[str, Any]:
        return {
            "team_id": self.team_id,
            "user_id": self.user_id,
            "name": self.name,
            "leader_agent_id": self.leader_agent_id,
            "status": self.status,
            "origin_run_id": self.origin_run_id,
            "created_at": self.created_at,
            "updated_at": self.updated_at,
            "archived_at": self.archived_at,
        }


class TeamRepo:
    def __init__(self, db: DatabasePool) -> None:
        self._db = db

    def create(
        self,
        *,
        team_id: str,
        user_id: int,
        name: str,
        leader_agent_id: str,
        status: str = "saved",
        origin_run_id: str | None = None,
        now: int | None = None,
    ) -> TeamRow:
        ts = int(now if now is not None else time.time())
        state = status if status in TEAM_STATUSES else "saved"
        with self._db.transaction() as conn:
            conn.execute(
                "INSERT INTO teams("
                "team_id, user_id, name, leader_agent_id, status, origin_run_id, "
                "created_at, updated_at"
                ") VALUES (?, ?, ?, ?, ?, ?, ?, ?) "
                "ON CONFLICT(team_id) DO UPDATE SET "
                "name = excluded.name, leader_agent_id = excluded.leader_agent_id, "
                "status = excluded.status, origin_run_id = excluded.origin_run_id, "
                "updated_at = excluded.updated_at",
                (team_id, user_id, name, leader_agent_id, state, origin_run_id, ts, ts),
            )
        row = self.get(team_id)
        if row is None:  # pragma: no cover - insert just succeeded
            raise RuntimeError("team insert disappeared")
        return row

    def get(self, team_id: str) -> TeamRow | None:
        with self._db.connect() as conn:
            row = conn.execute(
                "SELECT * FROM teams WHERE team_id = ?", (team_id,)
            ).fetchone()
        return TeamRow.from_row(row) if row is not None else None

    def list_for_user(
        self,
        user_id: int,
        *,
        statuses: Iterable[str] | None = None,
        limit: int = 100,
    ) -> list[TeamRow]:
        sql = "SELECT * FROM teams WHERE user_id = ?"
        params: list[Any] = [user_id]
        wanted = [status for status in (statuses or []) if status in TEAM_STATUSES]
        if wanted:
            placeholders = ",".join("?" for _ in wanted)
            sql += f" AND status IN ({placeholders})"  # noqa: S608 - placeholders only
            params.extend(wanted)
        sql += " ORDER BY updated_at DESC, team_id DESC LIMIT ?"
        params.append(max(int(limit), 1))
        with self._db.connect() as conn:
            rows = conn.execute(sql, tuple(params)).fetchall()
        return [TeamRow.from_row(row) for row in rows]

    def update_status(
        self,
        team_id: str,
        status: str,
        *,
        now: int | None = None,
    ) -> TeamRow | None:
        if status not in TEAM_STATUSES:
            raise ValueError(f"invalid team status: {status}")
        ts = int(now if now is not None else time.time())
        archived = ts if status == "archived" else None
        with self._db.transaction() as conn:
            conn.execute(
                "UPDATE teams SET status = ?, archived_at = ?, updated_at = ? "
                "WHERE team_id = ?",
                (status, archived, ts, team_id),
            )
        return self.get(team_id)

    def replace_members(
        self,
        team_id: str,
        member_ids: Iterable[str],
        *,
        roles: dict[str, str] | None = None,
        now: int | None = None,
    ) -> list[str]:
        ts = int(now if now is not None else time.time())
        wanted: list[str] = []
        seen: set[str] = set()
        for raw in member_ids:
            member_id = str(raw or "").strip()
            if not member_id or member_id in seen:
                continue
            seen.add(member_id)
            wanted.append(member_id)
        with self._db.transaction() as conn:
            conn.execute(
                "UPDATE team_members SET left_at = ? "
                "WHERE team_id = ? AND left_at IS NULL",
                (ts, team_id),
            )
            for member_id in wanted:
                role = (roles or {}).get(member_id, "member")
                conn.execute(
                    "INSERT INTO team_members(team_id, agent_id, role, joined_at, left_at) "
                    "VALUES (?, ?, ?, ?, NULL) "
                    "ON CONFLICT(team_id, agent_id) DO UPDATE SET "
                    "role = excluded.role, joined_at = excluded.joined_at, left_at = NULL",
                    (team_id, member_id, role, ts),
                )
        return wanted

    def member_ids(self, team_id: str) -> list[str]:
        with self._db.connect() as conn:
            rows = conn.execute(
                "SELECT agent_id FROM team_members "
                "WHERE team_id = ? AND left_at IS NULL ORDER BY joined_at ASC, agent_id ASC",
                (team_id,),
            ).fetchall()
        return [str(row["agent_id"]) for row in rows]

    def delete(self, team_id: str) -> None:
        with self._db.transaction() as conn:
            conn.execute("DELETE FROM team_members WHERE team_id = ?", (team_id,))
            conn.execute("DELETE FROM teams WHERE team_id = ?", (team_id,))


__all__ = ["TEAM_STATUSES", "TeamRepo", "TeamRow"]
