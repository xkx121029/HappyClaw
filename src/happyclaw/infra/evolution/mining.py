"""Mine observed failures into a ranked issue queue.

Signals are cheap and local: failed Bao tasks, rejected proposals and failed
evaluation runs. Each signal becomes an *issue* — a candidate change with
evidence — which the self-execution loop can claim.
"""

from __future__ import annotations

import difflib
import json
import re
import time
from dataclasses import dataclass, field
from typing import TYPE_CHECKING, Any

from happyclaw.infra.evolution.eval.metrics import EvalSnapshot
from happyclaw.infra.evolution.models import Proposal
from happyclaw.infra.evolution.signals import collect_signals
from happyclaw.infra.evolution.storage import JsonStore
from happyclaw.infra.evolution.targets import evolution_root
from happyclaw.infra.utils.paths import PathLayout
from happyclaw.infra.utils.ulid import new_ulid

if TYPE_CHECKING:
    from happyclaw.infra.db.repos.bao_tasks import BaoTaskRepo

ISSUE_STATUSES = frozenset({"open", "claimed", "done", "dismissed"})
DEDUPE_WINDOW_S = 30 * 86400
DEDUPE_RATIO = 0.8
MAX_ISSUES = 200

_RISK_WEIGHT = {"soul": 1.0, "agents": 0.9, "memory": 0.8, "skill": 0.6}
_WHITESPACE = re.compile(r"\s+")


def _key(text: str) -> str:
    return _WHITESPACE.sub(" ", (text or "").strip())[:60].lower()


def _int(value: Any, default: int = 0) -> int:
    try:
        return int(value)
    except (TypeError, ValueError):
        return default


def _float(value: Any, default: float = 0.0) -> float:
    try:
        return float(value)
    except (TypeError, ValueError):
        return default


@dataclass
class Issue:
    id: str
    agent_id: str
    target_path: str
    kind: str
    title: str
    evidence: dict[str, Any] = field(default_factory=dict)
    score: float = 0.0
    status: str = "open"
    created_at: int = 0
    updated_at: int = 0

    def to_dict(self) -> dict[str, Any]:
        return {
            "id": self.id,
            "agent_id": self.agent_id,
            "target_path": self.target_path,
            "kind": self.kind,
            "title": self.title,
            "evidence": self.evidence,
            "score": round(self.score, 4),
            "status": self.status,
            "created_at": self.created_at,
            "updated_at": self.updated_at,
        }

    @classmethod
    def from_dict(cls, payload: Any) -> Issue:
        data = payload if isinstance(payload, dict) else {}
        status = str(data.get("status") or "open")
        evidence = data.get("evidence")
        return cls(
            id=str(data.get("id") or ""),
            agent_id=str(data.get("agent_id") or ""),
            target_path=str(data.get("target_path") or ""),
            kind=str(data.get("kind") or "soul"),
            title=str(data.get("title") or ""),
            evidence=evidence if isinstance(evidence, dict) else {},
            score=_float(data.get("score")),
            status=status if status in ISSUE_STATUSES else "open",
            created_at=_int(data.get("created_at")),
            updated_at=_int(data.get("updated_at")),
        )


class IssueQueue:
    """JSON-backed queue under ``evolution/issues/``."""

    def __init__(self, paths: PathLayout) -> None:
        self._store = JsonStore(evolution_root(paths))

    def list(
        self,
        *,
        agent_id: str | None = None,
        status: str | None = None,
        limit: int = 50,
    ) -> list[Issue]:
        issues = [Issue.from_dict(item) for item in self._store.list_documents("issues")]
        if agent_id:
            issues = [item for item in issues if item.agent_id == agent_id]
        if status:
            issues = [item for item in issues if item.status == status]
        issues.sort(key=lambda item: (item.score, item.created_at), reverse=True)
        return issues[: max(int(limit), 1)]

    def get(self, issue_id: str) -> Issue | None:
        payload = self._store.read(f"issues/{issue_id}.json")
        return Issue.from_dict(payload) if isinstance(payload, dict) else None

    def add(
        self,
        *,
        agent_id: str,
        target_path: str,
        kind: str,
        title: str,
        evidence: dict[str, Any],
        score: float,
        now: int | None = None,
    ) -> Issue | None:
        """Insert unless a similar open issue already exists."""
        ts = int(now if now is not None else time.time())
        for existing in self.list(agent_id=agent_id, limit=MAX_ISSUES):
            if existing.status not in {"open", "claimed"}:
                continue
            if existing.target_path != target_path:
                continue
            if ts - existing.created_at > DEDUPE_WINDOW_S:
                continue
            if difflib.SequenceMatcher(None, existing.title, title).ratio() >= DEDUPE_RATIO:
                return None
        issue = Issue(
            id=new_ulid(),
            agent_id=agent_id,
            target_path=target_path,
            kind=kind,
            title=title,
            evidence=evidence,
            score=score,
            status="open",
            created_at=ts,
            updated_at=ts,
        )
        self._save(issue)
        return issue

    def claim(self, issue_id: str) -> Issue:
        return self._transition(issue_id, "claimed")

    def dismiss(self, issue_id: str) -> Issue:
        return self._transition(issue_id, "dismissed")

    def complete(self, issue_id: str) -> Issue:
        return self._transition(issue_id, "done")

    def _transition(self, issue_id: str, status: str) -> Issue:
        issue = self.get(issue_id)
        if issue is None:
            raise KeyError(issue_id)
        issue.status = status
        issue.updated_at = int(time.time())
        self._save(issue)
        return issue

    def _save(self, issue: Issue) -> None:
        self._store.write(f"issues/{issue.id}.json", issue.to_dict())


def _recency_weight(age_s: int) -> float:
    if age_s < 7 * 86400:
        return 1.0
    if age_s < 30 * 86400:
        return 0.7
    return 0.4


class SignalMiner:
    """Turn raw signals into scored issue candidates."""

    def __init__(
        self,
        *,
        bao_repo: BaoTaskRepo | None = None,
        proposals: list[Proposal] | None = None,
        eval_snapshots: list[EvalSnapshot] | None = None,
        audit_repo: Any | None = None,
        clock: Any = time.time,
    ) -> None:
        self._bao_repo = bao_repo
        self._proposals = proposals or []
        self._eval_snapshots = eval_snapshots or []
        self._audit_repo = audit_repo
        self._clock = clock

    def mine(self, *, agent_id: str, user_id: int | None = None) -> list[dict[str, Any]]:
        now = int(self._clock())
        candidates: list[dict[str, Any]] = []

        for signal in collect_signals(
            agent_id=agent_id, bao_repo=self._bao_repo, user_id=user_id, proposals=[]
        ):
            if signal.source != "bao_failed":
                continue
            age = max(now - signal.latest_at, 0)
            candidates.append(
                {
                    "agent_id": agent_id,
                    "target_path": "SOUL.md",
                    "kind": "soul",
                    "title": f"任务失败 {signal.count} 次：{signal.sample[:40]}",
                    "evidence": {
                        "source": "bao_failed",
                        "count": signal.count,
                        "sample": signal.sample,
                    },
                    "score": signal.count * _recency_weight(age) * _RISK_WEIGHT["soul"],
                }
            )

        groups: dict[tuple[str, str], list[Proposal]] = {}
        for proposal in self._proposals:
            if proposal.agent_id != agent_id or proposal.status != "rejected":
                continue
            key = (proposal.target_path, (proposal.rejected_reason or "").strip())
            groups.setdefault(key, []).append(proposal)
        for (target_path, reason), items in groups.items():
            kind = items[0].kind
            age = max(now - max(item.updated_at for item in items), 0)
            candidates.append(
                {
                    "agent_id": agent_id,
                    "target_path": target_path,
                    "kind": kind,
                    "title": f"同类提案被拒 {len(items)} 次：{reason or target_path}",
                    "evidence": {
                        "source": "proposal_rejected",
                        "count": len(items),
                        "reason": reason,
                    },
                    "score": len(items)
                    * _recency_weight(age)
                    * _RISK_WEIGHT.get(kind, 0.8),
                }
            )

        for snapshot in self._eval_snapshots:
            if snapshot.agent_id != agent_id or snapshot.failed <= 0:
                continue
            age = max(now - snapshot.created_at, 0)
            candidates.append(
                {
                    "agent_id": agent_id,
                    "target_path": "SOUL.md",
                    "kind": "soul",
                    "title": f"评估失败 {snapshot.failed}/{snapshot.total}",
                    "evidence": {
                        "source": "eval_low_score",
                        "snapshot": snapshot.id,
                        "failed": snapshot.failed,
                    },
                    "score": snapshot.failed
                    * _recency_weight(age)
                    * _RISK_WEIGHT["soul"],
                }
            )

        if self._bao_repo is not None and user_id is not None:
            corrections: dict[str, list[tuple[int, int, str]]] = {}
            for row in self._bao_repo.list_for_user(user_id, limit=200):
                if getattr(row, "agent_id", "") != agent_id:
                    continue
                detail = getattr(row, "error_text", "") or getattr(row, "task_text", "")
                latest = int(getattr(row, "updated_at", 0) or getattr(row, "dispatched_at", 0))
                eval_status = str(getattr(row, "eval_status", "") or "").strip()
                if eval_status in {"failed", "done_stuck"}:
                    candidates.append(
                        {
                            "agent_id": agent_id,
                            "target_path": "SOUL.md",
                            "kind": "soul",
                            "title": f"任务评估不通过（{eval_status}）：{(detail or '').strip()[:40]}",
                            "evidence": {
                                "source": "eval_low_score",
                                "eval_status": eval_status,
                                "sample": (detail or "").strip()[:160],
                            },
                            "score": _recency_weight(max(now - latest, 0))
                            * _RISK_WEIGHT["soul"],
                        }
                    )
                followups = _int(getattr(row, "followup_count", 0))
                if followups > 0:
                    corrections.setdefault(_key(detail), []).append(
                        (followups, latest, (detail or "").strip())
                    )
            for entries in corrections.values():
                total = sum(count for count, _, _ in entries)
                latest = max(ts for _, ts, _ in entries)
                sample = entries[0][2][:40]
                candidates.append(
                    {
                        "agent_id": agent_id,
                        "target_path": "SOUL.md",
                        "kind": "soul",
                        "title": f"用户追加纠正 {total} 次：{sample}",
                        "evidence": {
                            "source": "user_correction",
                            "count": total,
                            "sample": entries[0][2][:160],
                        },
                        "score": total
                        * _recency_weight(max(now - latest, 0))
                        * _RISK_WEIGHT["soul"],
                    }
                )

        if self._audit_repo is not None:
            denied: dict[str, list[int]] = {}
            try:
                rows = self._audit_repo.query(action="hitl.denied", limit=200)
            except Exception:  # noqa: BLE001 - mining must survive a bad audit table
                rows = []
            for row in rows:
                if str(getattr(row, "target", "") or "") != agent_id:
                    continue
                try:
                    payload = json.loads(str(getattr(row, "payload", "") or "{}"))
                except (TypeError, ValueError):
                    payload = {}
                tools = payload.get("tools") if isinstance(payload, dict) else None
                if not isinstance(tools, list):
                    continue
                ts = _int(getattr(row, "ts", 0))
                for tool in tools:
                    name = str(tool or "").strip()
                    if name:
                        denied.setdefault(name, []).append(ts)
            for tool, stamps in denied.items():
                latest = max(stamps)
                candidates.append(
                    {
                        "agent_id": agent_id,
                        "target_path": "AGENTS.md",
                        "kind": "agents",
                        "title": f"工具审批被拒 {len(stamps)} 次：{tool}",
                        "evidence": {
                            "source": "hitl_denied",
                            "tool": tool,
                            "count": len(stamps),
                        },
                        "score": len(stamps)
                        * _recency_weight(max(now - latest, 0))
                        * _RISK_WEIGHT["agents"],
                    }
                )

        candidates.sort(key=lambda item: item["score"], reverse=True)
        return candidates


__all__ = ["ISSUE_STATUSES", "Issue", "IssueQueue", "SignalMiner"]
