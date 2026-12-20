"""End-to-end wiring of the evolution endpoints (service + router, no HTTP)."""

from __future__ import annotations

from pathlib import Path

import pytest

from happyclaw.api.routers import evolution as api
from happyclaw.infra.errors import ErrorCode, HappyClawError
from happyclaw.infra.utils.paths import PathLayout


class FakeServices:
    settings_repo = None


class FakeServer:
    def __init__(self, paths: PathLayout) -> None:
        self.paths = paths
        self.services = FakeServices()


def _server(tmp_path: Path) -> FakeServer:
    home = tmp_path / "home"
    (home / "agents" / "main").mkdir(parents=True)
    return FakeServer(PathLayout(home))


def _body(content: str) -> api.ProposalCreateBody:
    return api.ProposalCreateBody(
        agent_id="main",
        kind="soul",
        target_path="SOUL.md",
        title="改进 SOUL",
        rationale="上轮任务失败",
        content=content,
    )


async def test_status_reports_switches(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.delenv("HAPPYCLAW_EVOLUTION", raising=False)
    monkeypatch.delenv("HAPPYCLAW_EVOLUTION_CODE", raising=False)
    status = await api.evolution_status(server=_server(tmp_path), _=None)

    assert status["enabled"] is True
    assert status["code_lab"]["enabled"] is False
    assert status["counts"] == {"proposals": 0, "pending": 0}
    assert status["current_version"]


async def test_proposal_flow_through_the_router(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.delenv("HAPPYCLAW_EVOLUTION", raising=False)
    server = _server(tmp_path)
    content = "# 新准则\n\n" + "\n".join(f"## 规则 {i}" for i in range(20))

    created = await api.create_proposal(_body(content), server=server, _=None)
    assert created["status"] == "ready"
    assert created["gate"]["status"] == "pass"

    detail = await api.get_proposal(created["id"], server=server, _=None)
    assert "+# 新准则" in detail["diff"]

    applied = await api.apply_proposal(created["id"], api.ApplyBody(force=True), server=server, _=None)
    assert applied["status"] == "applied"

    current = await api.read_evolution_target(
        agent_id="main", kind="soul", path="SOUL.md", server=server, _=None
    )
    assert current["content"] == content

    reverted = await api.revert_proposal(created["id"], server=server, _=None)
    assert reverted["status"] == "reverted"


async def test_missing_proposal_returns_a_typed_error(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.delenv("HAPPYCLAW_EVOLUTION", raising=False)
    server = _server(tmp_path)

    with pytest.raises(HappyClawError) as excinfo:
        await api.get_proposal("missing", server=server, _=None)
    assert excinfo.value.code == ErrorCode.EVOLUTION_PROPOSAL_NOT_FOUND


async def test_targets_listing_includes_skill_files(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.delenv("HAPPYCLAW_EVOLUTION", raising=False)
    server = _server(tmp_path)
    skill_dir = server.paths.agent_workspace("main") / "skills" / "demo"
    skill_dir.mkdir(parents=True)
    (skill_dir / "SKILL.md").write_text("---\nname: demo\ndescription: d\n---\n", encoding="utf-8")

    result = await api.evolution_targets(agent_id="main", server=server, _=None)
    paths = {item["path"] for item in result["targets"]}
    assert "SOUL.md" in paths
    assert "skills/demo/SKILL.md" in paths
