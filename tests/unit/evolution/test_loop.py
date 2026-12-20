"""Loop: pause switch, interval floor and runtime wiring."""

from __future__ import annotations

from types import SimpleNamespace
from typing import Any

from happyclaw.infra.evolution.loop import EvolutionLoop, EvolutionRuntime
from happyclaw.infra.evolution.models import GateReport, Proposal
from happyclaw.infra.utils.paths import PathLayout


class FakeSettings:
    def __init__(self, **values: str) -> None:
        self.data = dict(values)

    def get(self, key: str) -> str | None:
        return self.data.get(key)

    def set(self, key: str, value: str) -> None:
        self.data[key] = value


def _proposal() -> Proposal:
    return Proposal(
        id="p1",
        agent_id="main",
        kind="soul",
        target_path="SOUL.md",
        title="t",
        rationale="",
        content="# x\n",
        base_sha256="",
        status="rejected",
        gate=GateReport(status="pass"),
        evidence={},
        versions=[],
        created_at=1,
        updated_at=1,
        applied_at=None,
        rejected_reason="太激进",
    )


class FakeService:
    def __init__(self) -> None:
        self.created: list[dict[str, Any]] = []

    def list_proposals(self, **kwargs: Any) -> list[Proposal]:
        return [_proposal()]

    def read_target(self, **kwargs: Any) -> str:
        return "# old\n"

    def create_proposal(self, **kwargs: Any) -> Any:
        self.created.append(kwargs)
        return SimpleNamespace(id="p1", gate=SimpleNamespace(status="pass"))


async def test_tick_once_skips_when_paused() -> None:
    calls: list[int] = []

    async def tick() -> dict[str, Any]:
        calls.append(1)
        return {"ok": True}

    loop = EvolutionLoop(
        tick=tick, settings_repo=FakeSettings(**{"evolution.paused": "1"})
    )
    assert await loop.tick_once() == {"skipped": "paused"}
    assert calls == []


async def test_tick_once_calls_tick() -> None:
    async def tick() -> dict[str, Any]:
        return {"ok": True}

    loop = EvolutionLoop(tick=tick, settings_repo=FakeSettings())
    assert await loop.tick_once() == {"ok": True}


def test_interval_has_a_floor() -> None:
    async def tick() -> dict[str, Any]:
        return {}

    loop = EvolutionLoop(
        tick=tick, settings_repo=FakeSettings(**{"evolution.mine_interval_s": "10"})
    )
    assert loop._interval() == 60


async def test_runtime_mines_and_executes(tmp_path) -> None:
    service = FakeService()

    async def generate(issue: Any, current: str) -> str:
        return "# new\n"

    runtime = EvolutionRuntime(
        paths=PathLayout(tmp_path / "home"),
        settings_repo=FakeSettings(),
        bao_repo=None,
        service_factory=lambda: service,
        lab_factory=lambda: None,
        generate=generate,
        agent_id="main",
        user_id=1,
    )
    result = await runtime.tick()
    assert result["mined"] == 1
    assert result["proposal_id"] == "p1"
    assert service.created[0]["target_path"] == "SOUL.md"
