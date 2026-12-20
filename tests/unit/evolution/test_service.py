"""Proposal lifecycle: snapshots, apply, revert and allowlist enforcement."""

from __future__ import annotations

from pathlib import Path

import pytest

from happyclaw.infra.errors import ErrorCode, HappyClawError
from happyclaw.infra.evolution.service import EvolutionService
from happyclaw.infra.utils.paths import PathLayout

BODY = "# 标题\n\n" + "\n".join(f"## 段落 {index}" for index in range(20))


def _service(home: Path) -> EvolutionService:
    return EvolutionService(paths=PathLayout(home))


def _workspace(home: Path) -> Path:
    workspace = home / "agents" / "main"
    workspace.mkdir(parents=True, exist_ok=True)
    return workspace


def _create(service: EvolutionService, content: str, *, kind: str = "soul") -> str:
    proposal = service.create_proposal(
        agent_id="main",
        kind=kind,
        target_path="SOUL.md" if kind == "soul" else "AGENTS.md",
        title="改进",
        rationale="上轮任务失败",
        content=content,
    )
    return proposal.id


def test_diff_still_shows_the_change_after_apply(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Post-apply the file already holds the new body; diff uses the snapshot."""
    monkeypatch.delenv("HAPPYCLAW_EVOLUTION", raising=False)
    home = tmp_path / "home"
    workspace = _workspace(home)
    (workspace / "SOUL.md").write_bytes(b"# old body\n\n## keep\n")

    service = _service(home)
    proposal_id = _create(service, BODY)
    service.apply(proposal_id)

    detail = service.diff(service.get_proposal(proposal_id))

    assert "-# old body" in detail
    assert "+# 标题" in detail


def test_create_proposal_is_gated_and_ready(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.delenv("HAPPYCLAW_EVOLUTION", raising=False)
    home = tmp_path / "home"
    service = _service(home)
    _workspace(home)
    proposal_id = _create(service, "# 标题\n\n" + "\n".join(f"## 段落 {i}" for i in range(20)))

    proposal = service.get_proposal(proposal_id)
    assert proposal.status == "ready"
    assert proposal.gate.status == "pass"
    assert proposal.versions == []


def test_apply_snapshots_and_revert_restores(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.delenv("HAPPYCLAW_EVOLUTION", raising=False)
    home = tmp_path / "home"
    workspace = _workspace(home)
    original = "# 原版\n\n" + "\n".join(f"## 旧段落 {i}" for i in range(20)) + "\n"
    (workspace / "SOUL.md").write_text(original, encoding="utf-8")

    service = _service(home)
    updated = "# 新版\n\n" + "\n".join(f"## 新段落 {i}" for i in range(20)) + "\n"
    proposal_id = _create(service, updated)

    applied = service.apply(proposal_id)
    assert applied.status == "applied"
    assert len(applied.versions) == 1
    assert (workspace / "SOUL.md").read_text(encoding="utf-8") == updated

    reverted = service.revert(proposal_id)
    assert reverted.status == "reverted"
    assert (workspace / "SOUL.md").read_text(encoding="utf-8") == original


def test_reapplying_identical_content_is_refused(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A second apply of the same body is a no-op, so the gate refuses it."""
    monkeypatch.delenv("HAPPYCLAW_EVOLUTION", raising=False)
    home = tmp_path / "home"
    workspace = _workspace(home)
    (workspace / "SOUL.md").write_text("# 原版\n\n" + "\n".join(["## x"] * 20), encoding="utf-8")

    service = _service(home)
    proposal_id = _create(service, "# 新版\n\n" + "\n".join(["## y"] * 20))
    service.apply(proposal_id)

    with pytest.raises(HappyClawError) as excinfo:
        service.apply(proposal_id)
    assert excinfo.value.code == ErrorCode.EVOLUTION_GATE_FAILED
    assert service.get_proposal(proposal_id).versions[0].version == 1


def test_reject_blocks_apply(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.delenv("HAPPYCLAW_EVOLUTION", raising=False)
    home = tmp_path / "home"
    _workspace(home)
    service = _service(home)
    proposal_id = _create(service, "# 新版\n\n" + "\n".join(["## y"] * 20))

    service.reject(proposal_id, reason="不需要")
    with pytest.raises(HappyClawError) as excinfo:
        service.apply(proposal_id)
    assert excinfo.value.code == ErrorCode.EVOLUTION_GATE_FAILED


def test_target_outside_allowlist_is_rejected(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.delenv("HAPPYCLAW_EVOLUTION", raising=False)
    home = tmp_path / "home"
    _workspace(home)
    service = _service(home)

    with pytest.raises(HappyClawError) as excinfo:
        service.create_proposal(
            agent_id="main",
            kind="soul",
            target_path="../escape.md",
            title="越界",
            rationale="",
            content="# 越界\n",
        )
    assert excinfo.value.code == ErrorCode.EVOLUTION_TARGET_INVALID


def test_list_proposals_filters_by_agent_and_status(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.delenv("HAPPYCLAW_EVOLUTION", raising=False)
    home = tmp_path / "home"
    _workspace(home)
    service = _service(home)
    _create(service, "# 新版\n\n" + "\n".join(["## y"] * 20))

    assert len(service.list_proposals(agent_id="main")) == 1
    assert service.list_proposals(agent_id="other") == []
    assert len(service.list_proposals(status="ready")) == 1
    assert service.list_proposals(status="applied") == []


def test_disabled_switch_blocks_writes(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setenv("HAPPYCLAW_EVOLUTION", "0")
    home = tmp_path / "home"
    _workspace(home)
    service = _service(home)

    with pytest.raises(HappyClawError) as excinfo:
        service.create_proposal(
            agent_id="main",
            kind="soul",
            target_path="SOUL.md",
            title="关闭",
            rationale="",
            content="# 标题\n",
        )
    assert excinfo.value.code == ErrorCode.EVOLUTION_DISABLED
