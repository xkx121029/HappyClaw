"""Proposal lifecycle for agent self-iteration.

A proposal is created (by the agent tool or the dashboard), gated
deterministically, then applied or rejected by the user. Applying always writes
a snapshot of the previous body first, so ``revert`` can restore it without any
database migration.
"""

from __future__ import annotations

import difflib
import time
from collections.abc import Callable
from pathlib import Path
from typing import TYPE_CHECKING, Any

from happyclaw.infra.errors import ErrorCode, HappyClawError
from happyclaw.infra.evolution import gate as gate_module
from happyclaw.infra.evolution.flags import code_lab_enabled, code_lab_root, evolution_enabled
from happyclaw.infra.evolution.models import GateReport, Proposal, ProposalVersion
from happyclaw.infra.evolution.storage import JsonStore
from happyclaw.infra.evolution.targets import (
    KIND_TARGETS,
    TargetError,
    evolution_root,
    read_snapshot,
    read_text,
    resolve_target,
    sha256_text,
    snapshot_text,
    validate_agent_id,
    write_text_atomic,
)
from happyclaw.infra.utils.paths import PathLayout
from happyclaw.infra.utils.ulid import new_ulid

if TYPE_CHECKING:
    from happyclaw.infra.db.repos.bao_tasks import BaoTaskRepo
    from happyclaw.infra.db.repos.settings import SettingsRepo

MAX_PROPOSALS = 200


def _now(clock: Callable[[], float]) -> int:
    return int(clock())


class EvolutionService:
    """Create, gate, apply and revert self-evolution proposals."""

    def __init__(
        self,
        *,
        paths: PathLayout,
        settings_repo: SettingsRepo | None = None,
        bao_repo: BaoTaskRepo | None = None,
        clock: Callable[[], float] = time.time,
    ) -> None:
        self._paths = paths
        self._settings = settings_repo
        self._bao_repo = bao_repo
        self._clock = clock
        self._store = JsonStore(evolution_root(paths))

    # -- status -----------------------------------------------------------

    def status(self) -> dict[str, Any]:
        proposals = self._store.list_documents("proposals")
        pending = sum(1 for item in proposals if item.get("status") in {"draft", "ready"})
        root = code_lab_root()
        return {
            "enabled": evolution_enabled(),
            "code_lab": {
                "enabled": code_lab_enabled(),
                "root": str(root) if root is not None else None,
            },
            "counts": {"proposals": len(proposals), "pending": pending},
        }

    # -- targets ----------------------------------------------------------

    def targets(self, agent_id: str) -> list[dict[str, Any]]:
        try:
            agent = validate_agent_id(agent_id)
        except TargetError as exc:
            raise HappyClawError(ErrorCode.EVOLUTION_TARGET_INVALID, str(exc)) from exc
        workspace = self._paths.agent_workspace(agent)
        entries: list[dict[str, Any]] = []
        for kind, names in KIND_TARGETS.items():
            for name in names:
                entries.append(self._target_entry(kind, name, workspace / name))
        skills_dir = workspace / "skills"
        if skills_dir.is_dir():
            for skill_file in sorted(skills_dir.glob("*/SKILL.md")):
                entries.append(
                    self._target_entry(
                        "skill", skill_file.relative_to(workspace).as_posix(), skill_file
                    )
                )
            for reference in sorted(skills_dir.glob("*/references/*.md")):
                entries.append(
                    self._target_entry(
                        "skill", reference.relative_to(workspace).as_posix(), reference
                    )
                )
        return entries

    @staticmethod
    def _target_entry(kind: str, relative: str, path: Path) -> dict[str, Any]:
        text = read_text(path)
        return {
            "kind": kind,
            "path": relative,
            "exists": text is not None,
            "size": len(text.encode("utf-8")) if text is not None else 0,
            "sha256": sha256_text(text) if text is not None else "",
        }

    def read_target(self, *, agent_id: str, kind: str, target_path: str) -> str:
        """Return the current body of an allowlisted target (empty when missing)."""
        self._require_enabled()
        try:
            path = resolve_target(self._paths, agent_id, kind, target_path)
        except TargetError as exc:
            raise HappyClawError(ErrorCode.EVOLUTION_TARGET_INVALID, str(exc)) from exc
        return read_text(path) or ""

    def signals(
        self, *, agent_id: str, user_id: int | None = None, limit: int = 10
    ) -> list[dict[str, Any]]:
        """Aggregate observed failures into evidence for the next proposal."""
        from happyclaw.infra.evolution.signals import collect_signals  # noqa: PLC0415

        try:
            agent = validate_agent_id(agent_id)
        except TargetError as exc:
            raise HappyClawError(ErrorCode.EVOLUTION_TARGET_INVALID, str(exc)) from exc
        proposals = self.list_proposals(agent_id=agent, limit=MAX_PROPOSALS)
        return [
            signal.to_dict()
            for signal in collect_signals(
                agent_id=agent,
                bao_repo=self._bao_repo,
                user_id=user_id,
                proposals=proposals,
                limit=limit,
            )
        ]

    # -- proposals --------------------------------------------------------

    def create_proposal(
        self,
        *,
        agent_id: str,
        kind: str,
        target_path: str,
        title: str,
        rationale: str,
        content: str,
        evidence: dict[str, Any] | None = None,
    ) -> Proposal:
        self._require_enabled()
        try:
            agent = validate_agent_id(agent_id)
            path = resolve_target(self._paths, agent, kind, target_path)
        except TargetError as exc:
            raise HappyClawError(ErrorCode.EVOLUTION_TARGET_INVALID, str(exc)) from exc

        current = read_text(path)
        base_sha = sha256_text(current) if current is not None else ""
        report = gate_module.evaluate(
            kind=kind,
            target_path=target_path,
            content=content,
            current=current,
            base_sha256=base_sha,
        )
        now = _now(self._clock)
        proposal = Proposal(
            id=new_ulid(),
            agent_id=agent,
            kind=kind,
            target_path=target_path,
            title=(title or "").strip() or "未命名提案",
            rationale=(rationale or "").strip(),
            content=content,
            base_sha256=base_sha,
            status="ready" if report.status != "fail" else "draft",
            gate=report,
            evidence=evidence or {},
            created_at=now,
            updated_at=now,
        )
        self._save(proposal)
        self._prune()
        return proposal

    def list_proposals(
        self,
        *,
        agent_id: str | None = None,
        status: str | None = None,
        limit: int = 50,
    ) -> list[Proposal]:
        proposals = [Proposal.from_dict(item) for item in self._store.list_documents("proposals")]
        if agent_id:
            proposals = [item for item in proposals if item.agent_id == agent_id]
        if status:
            proposals = [item for item in proposals if item.status == status]
        return proposals[: max(int(limit), 1)]

    def get_proposal(self, proposal_id: str) -> Proposal:
        payload = self._store.read(f"proposals/{proposal_id}.json")
        if not isinstance(payload, dict):
            raise HappyClawError(
                ErrorCode.EVOLUTION_PROPOSAL_NOT_FOUND, f"proposal {proposal_id} not found"
            )
        return Proposal.from_dict(payload)

    def evaluate(self, proposal_id: str) -> Proposal:
        proposal = self.get_proposal(proposal_id)
        path = self._resolve(proposal)
        current = read_text(path)
        report = gate_module.evaluate(
            kind=proposal.kind,
            target_path=proposal.target_path,
            content=proposal.content,
            current=current,
            base_sha256=proposal.base_sha256,
        )
        proposal.gate = report
        if proposal.status in {"draft", "ready"}:
            proposal.status = "ready" if report.status != "fail" else "draft"
        proposal.updated_at = _now(self._clock)
        self._save(proposal)
        return proposal

    def apply(self, proposal_id: str, *, force: bool = False) -> Proposal:
        self._require_enabled()
        proposal = self.get_proposal(proposal_id)
        if proposal.status == "rejected":
            raise HappyClawError(ErrorCode.EVOLUTION_GATE_FAILED, "提案已被拒绝，不能应用")
        path = self._resolve(proposal)
        current = read_text(path)
        report = gate_module.evaluate(
            kind=proposal.kind,
            target_path=proposal.target_path,
            content=proposal.content,
            current=current,
            base_sha256=proposal.base_sha256,
        )
        proposal.gate = report
        if report.status == "fail":
            self._save(proposal)
            raise HappyClawError(
                ErrorCode.EVOLUTION_GATE_FAILED,
                "门禁未通过，不能应用",
                details={"issues": [issue.to_dict() for issue in report.issues]},
            )
        if report.status == "warn" and not force:
            self._save(proposal)
            raise HappyClawError(
                ErrorCode.EVOLUTION_GATE_FAILED,
                "门禁存在告警，需要显式确认后才能应用",
                details={"issues": [issue.to_dict() for issue in report.issues]},
            )

        version = len(proposal.versions) + 1
        snapshot = snapshot_text(self._paths, proposal.id, version, current or "")
        write_text_atomic(path, proposal.content)
        now = _now(self._clock)
        proposal.versions.append(
            ProposalVersion(
                version=version,
                sha256=sha256_text(proposal.content),
                snapshot=snapshot,
                applied_at=now,
            )
        )
        proposal.status = "applied"
        proposal.applied_at = now
        proposal.updated_at = now
        self._save(proposal)
        return proposal

    def revert(self, proposal_id: str) -> Proposal:
        self._require_enabled()
        proposal = self.get_proposal(proposal_id)
        if not proposal.versions:
            raise HappyClawError(ErrorCode.EVOLUTION_GATE_FAILED, "提案还没有应用过，无法回滚")
        last = proposal.versions[-1]
        snapshot = read_snapshot(self._paths, last.snapshot)
        if snapshot is None:
            raise HappyClawError(
                ErrorCode.EVOLUTION_GATE_FAILED, f"快照缺失：{last.snapshot}"
            )
        path = self._resolve(proposal)
        write_text_atomic(path, snapshot)
        proposal.status = "reverted"
        proposal.updated_at = _now(self._clock)
        self._save(proposal)
        return proposal

    def record_eval(self, proposal_id: str, payload: dict[str, Any]) -> Proposal:
        """Attach an evaluation summary to a proposal's evidence."""
        proposal = self.get_proposal(proposal_id)
        proposal.evidence["eval"] = payload
        proposal.updated_at = _now(self._clock)
        self._save(proposal)
        return proposal

    def reject(self, proposal_id: str, *, reason: str = "") -> Proposal:
        proposal = self.get_proposal(proposal_id)
        proposal.status = "rejected"
        proposal.rejected_reason = (reason or "").strip() or None
        proposal.updated_at = _now(self._clock)
        self._save(proposal)
        return proposal

    def diff(self, proposal: Proposal) -> str:
        """Return a unified diff between the base body and the proposal body.

        Once a proposal has been applied the file already holds the new body, so
        comparing against it would show nothing. Use the pre-apply snapshot
        instead: that is the change this proposal actually made.
        """
        path = self._resolve(proposal)
        base = read_text(path) or ""
        if proposal.versions:
            snapshot = read_snapshot(self._paths, proposal.versions[-1].snapshot)
            if snapshot is not None:
                base = snapshot
        return "".join(
            difflib.unified_diff(
                base.splitlines(keepends=True),
                proposal.content.splitlines(keepends=True),
                fromfile=f"a/{proposal.target_path}",
                tofile=f"b/{proposal.target_path}",
            )
        )

    # -- internals --------------------------------------------------------

    def _resolve(self, proposal: Proposal) -> Path:
        try:
            return resolve_target(
                self._paths, proposal.agent_id, proposal.kind, proposal.target_path
            )
        except TargetError as exc:
            raise HappyClawError(ErrorCode.EVOLUTION_TARGET_INVALID, str(exc)) from exc

    def _save(self, proposal: Proposal) -> None:
        self._store.write(f"proposals/{proposal.id}.json", proposal.to_dict())

    def _prune(self) -> None:
        documents = self._store.list_documents("proposals")
        if len(documents) <= MAX_PROPOSALS:
            return
        for item in documents[MAX_PROPOSALS:]:
            proposal_id = str(item.get("id") or "")
            if not proposal_id:
                continue
            try:
                self._store.path(f"proposals/{proposal_id}.json").unlink()
            except OSError:
                continue

    def _require_enabled(self) -> None:
        if not evolution_enabled():
            raise HappyClawError(ErrorCode.EVOLUTION_DISABLED, "自迭代功能已关闭")


def gate_report_dict(report: GateReport) -> dict[str, Any]:
    return report.to_dict()


__all__ = ["EvolutionService", "MAX_PROPOSALS", "gate_report_dict"]
