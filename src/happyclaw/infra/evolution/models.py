"""Typed records for the self-evolution ledger.

The records are plain dataclasses with explicit ``to_dict`` / ``from_dict``
helpers so the JSON on disk stays readable and forward-compatible: unknown keys
are ignored and missing keys fall back to a documented default.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any

PROPOSAL_STATUSES = frozenset({"draft", "ready", "applied", "reverted", "rejected"})
GATE_STATUSES = frozenset({"pass", "warn", "fail"})
CODE_JOB_STATUSES = frozenset({"running", "checked", "approved", "discarded", "failed"})
ATTEMPT_STATUSES = frozenset({"pending", "confirmed", "failed", "rolled_back"})


def _text(value: Any, default: str = "") -> str:
    return value if isinstance(value, str) else default


def _int(value: Any, default: int = 0) -> int:
    try:
        return int(value)
    except (TypeError, ValueError):
        return default


def _optional_int(value: Any) -> int | None:
    if value is None:
        return None
    try:
        return int(value)
    except (TypeError, ValueError):
        return None


@dataclass(frozen=True)
class GateIssue:
    level: str
    code: str
    message: str

    def to_dict(self) -> dict[str, str]:
        return {"level": self.level, "code": self.code, "message": self.message}

    @classmethod
    def from_dict(cls, payload: Any) -> GateIssue:
        if not isinstance(payload, dict):
            return cls(level="warn", code="unknown", message="")
        return cls(
            level=_text(payload.get("level"), "warn"),
            code=_text(payload.get("code"), "unknown"),
            message=_text(payload.get("message")),
        )


@dataclass(frozen=True)
class GateReport:
    status: str
    issues: tuple[GateIssue, ...] = ()

    @classmethod
    def from_issues(cls, issues: list[GateIssue]) -> GateReport:
        if any(issue.level == "fail" for issue in issues):
            status = "fail"
        elif any(issue.level == "warn" for issue in issues):
            status = "warn"
        else:
            status = "pass"
        return cls(status=status, issues=tuple(issues))

    def to_dict(self) -> dict[str, Any]:
        return {
            "status": self.status,
            "issues": [issue.to_dict() for issue in self.issues],
        }

    @classmethod
    def from_dict(cls, payload: Any) -> GateReport:
        if not isinstance(payload, dict):
            return cls(status="fail", issues=())
        issues = tuple(GateIssue.from_dict(item) for item in payload.get("issues") or ())
        status = _text(payload.get("status"), "fail")
        return cls(status=status if status in GATE_STATUSES else "fail", issues=issues)


@dataclass(frozen=True)
class ProposalVersion:
    version: int
    sha256: str
    snapshot: str
    applied_at: int

    def to_dict(self) -> dict[str, Any]:
        return {
            "version": self.version,
            "sha256": self.sha256,
            "snapshot": self.snapshot,
            "applied_at": self.applied_at,
        }

    @classmethod
    def from_dict(cls, payload: Any) -> ProposalVersion:
        data = payload if isinstance(payload, dict) else {}
        return cls(
            version=_int(data.get("version")),
            sha256=_text(data.get("sha256")),
            snapshot=_text(data.get("snapshot")),
            applied_at=_int(data.get("applied_at")),
        )


@dataclass
class Proposal:
    id: str
    agent_id: str
    kind: str
    target_path: str
    title: str
    rationale: str
    content: str
    base_sha256: str
    status: str
    gate: GateReport
    evidence: dict[str, Any] = field(default_factory=dict)
    versions: list[ProposalVersion] = field(default_factory=list)
    created_at: int = 0
    updated_at: int = 0
    applied_at: int | None = None
    rejected_reason: str | None = None

    def to_dict(self) -> dict[str, Any]:
        return {
            "id": self.id,
            "agent_id": self.agent_id,
            "kind": self.kind,
            "target_path": self.target_path,
            "title": self.title,
            "rationale": self.rationale,
            "content": self.content,
            "base_sha256": self.base_sha256,
            "status": self.status,
            "gate": self.gate.to_dict(),
            "evidence": self.evidence,
            "versions": [item.to_dict() for item in self.versions],
            "created_at": self.created_at,
            "updated_at": self.updated_at,
            "applied_at": self.applied_at,
            "rejected_reason": self.rejected_reason,
        }

    @classmethod
    def from_dict(cls, payload: Any) -> Proposal:
        data = payload if isinstance(payload, dict) else {}
        evidence = data.get("evidence")
        status = _text(data.get("status"), "draft")
        return cls(
            id=_text(data.get("id")),
            agent_id=_text(data.get("agent_id")),
            kind=_text(data.get("kind")),
            target_path=_text(data.get("target_path")),
            title=_text(data.get("title")),
            rationale=_text(data.get("rationale")),
            content=_text(data.get("content")),
            base_sha256=_text(data.get("base_sha256")),
            status=status if status in PROPOSAL_STATUSES else "draft",
            gate=GateReport.from_dict(data.get("gate")),
            evidence=evidence if isinstance(evidence, dict) else {},
            versions=[ProposalVersion.from_dict(item) for item in data.get("versions") or ()],
            created_at=_int(data.get("created_at")),
            updated_at=_int(data.get("updated_at")),
            applied_at=_optional_int(data.get("applied_at")),
            rejected_reason=(
                _text(data.get("rejected_reason")) if data.get("rejected_reason") else None
            ),
        )


@dataclass
class CodeJob:
    id: str
    agent_id: str
    goal: str
    source_root: str
    work_dir: str
    status: str
    stage: str
    checks: list[dict[str, Any]] = field(default_factory=list)
    diff: str | None = None
    build: dict[str, Any] | None = None
    created_at: int = 0
    updated_at: int = 0
    error: str | None = None
    approved_at: int | None = None

    def to_dict(self) -> dict[str, Any]:
        return {
            "id": self.id,
            "agent_id": self.agent_id,
            "goal": self.goal,
            "source_root": self.source_root,
            "work_dir": self.work_dir,
            "status": self.status,
            "stage": self.stage,
            "checks": self.checks,
            "diff": self.diff,
            "build": self.build,
            "created_at": self.created_at,
            "updated_at": self.updated_at,
            "error": self.error,
            "approved_at": self.approved_at,
        }

    @classmethod
    def from_dict(cls, payload: Any) -> CodeJob:
        data = payload if isinstance(payload, dict) else {}
        status = _text(data.get("status"), "running")
        checks = data.get("checks")
        build = data.get("build")
        return cls(
            id=_text(data.get("id")),
            agent_id=_text(data.get("agent_id")),
            goal=_text(data.get("goal")),
            source_root=_text(data.get("source_root")),
            work_dir=_text(data.get("work_dir")),
            status=status if status in CODE_JOB_STATUSES else "running",
            stage=_text(data.get("stage"), "created"),
            checks=[item for item in checks if isinstance(item, dict)] if isinstance(checks, list) else [],
            diff=_text(data.get("diff")) if data.get("diff") else None,
            build=build if isinstance(build, dict) else None,
            created_at=_int(data.get("created_at")),
            updated_at=_int(data.get("updated_at")),
            error=_text(data.get("error")) if data.get("error") else None,
            approved_at=_optional_int(data.get("approved_at")),
        )


@dataclass
class UpgradeAttempt:
    id: str
    from_version: str
    to_version: str
    channel: str
    auto: bool
    status: str
    boots: int = 0
    started_at: int = 0
    finished_at: int | None = None
    error: str | None = None
    rollback_recommended: bool = False

    def to_dict(self) -> dict[str, Any]:
        return {
            "id": self.id,
            "from_version": self.from_version,
            "to_version": self.to_version,
            "channel": self.channel,
            "auto": self.auto,
            "status": self.status,
            "boots": self.boots,
            "started_at": self.started_at,
            "finished_at": self.finished_at,
            "error": self.error,
            "rollback_recommended": self.rollback_recommended,
        }

    @classmethod
    def from_dict(cls, payload: Any) -> UpgradeAttempt:
        data = payload if isinstance(payload, dict) else {}
        status = _text(data.get("status"), "pending")
        return cls(
            id=_text(data.get("id")),
            from_version=_text(data.get("from_version")),
            to_version=_text(data.get("to_version")),
            channel=_text(data.get("channel"), "stable"),
            auto=bool(data.get("auto")),
            status=status if status in ATTEMPT_STATUSES else "pending",
            boots=_int(data.get("boots")),
            started_at=_int(data.get("started_at")),
            finished_at=_optional_int(data.get("finished_at")),
            error=_text(data.get("error")) if data.get("error") else None,
            rollback_recommended=bool(data.get("rollback_recommended")),
        )


__all__ = [
    "ATTEMPT_STATUSES",
    "CODE_JOB_STATUSES",
    "GATE_STATUSES",
    "PROPOSAL_STATUSES",
    "CodeJob",
    "GateIssue",
    "GateReport",
    "Proposal",
    "ProposalVersion",
    "UpgradeAttempt",
]
