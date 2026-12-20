"""Planner scoring and single/team/generated decisions."""

from __future__ import annotations

import json
from pathlib import Path
from types import SimpleNamespace
from typing import Any

from happyclaw.infra.bao.planner import build_plan


def _row(
    agent_id: str,
    name: str,
    domains: list[str],
    *,
    model: str = "gpt-5",
    visibility: str = "library",
    state: str = "idle",
    kind: str = "expert",
    bao_scope: str | None = None,
) -> Any:
    caps = {
        "domains": domains,
        "tools": [],
        "skills": [],
        "model_tier": "standard",
        "io": {},
    }
    return SimpleNamespace(
        agent_id=agent_id,
        name=name,
        description="",
        template_name=None,
        default_model=model,
        last_state=state,
        visibility=visibility,
        kind=kind,
        bao_scope=bao_scope,
        config_json=None,
        capabilities_json=json.dumps(caps),
    )


class _FakeTeams:
    def __init__(self, members: dict[str, list[str]]) -> None:
        self._members = members

    def member_ids(self, team_id: str) -> list[str]:
        return list(self._members.get(team_id, []))


class _FakeRegistry:
    def __init__(self, rows: list[Any], members: dict[str, list[str]]) -> None:
        self._rows = rows
        self.teams = _FakeTeams(members)

    def list_agents(self, user_id: int) -> list[Any]:
        return list(self._rows)


class _FakeAgentRepo:
    def list_shared(self, **_: Any) -> list[Any]:
        return []


class _FakeServices:
    agent_repo = _FakeAgentRepo()


class _FakeServer:
    def __init__(self, rows: list[Any], members: dict[str, list[str]] | None = None) -> None:
        self.app_runtime = SimpleNamespace(
            agent_registry=_FakeRegistry(rows, members or {})
        )
        self.services = _FakeServices()
        self.paths = SimpleNamespace(agents_dir=Path("/tmp/happyclaw/agents"))


_USER = SimpleNamespace(id=1, is_admin=True)


def test_single_plan_picks_the_domain_match() -> None:
    server = _FakeServer(
        [
            _row("writer", "周报专家", ["writing"]),
            _row("coder", "代码专家", ["coding"]),
        ]
    )
    plan = build_plan(server, _USER, "写一份周报")
    assert plan.mode == "single"
    assert plan.members[0].agent_id == "writer"
    assert plan.confidence >= 0.5
    assert plan.needs_target is False


def test_team_plan_when_request_spans_domains() -> None:
    server = _FakeServer(
        [
            _row("research", "调研专家", ["research"]),
            _row("writer", "报告专家", ["writing"]),
            _row("data", "数据专家", ["data"]),
        ]
    )
    plan = build_plan(server, _USER, "调研竞品并写报告，同时做数据可视化")
    assert plan.mode == "team"
    assert len(plan.members) >= 2
    assert {"research", "writer"} <= {member.agent_id for member in plan.members}


def test_generated_spec_when_no_domain_match() -> None:
    server = _FakeServer([_row("coder", "代码专家", ["coding"])])
    plan = build_plan(server, _USER, "翻译一份法语合同")
    assert plan.needs_target is True
    assert plan.generated is not None
    assert plan.generated["visibility"] == "run"
    assert plan.generated["origin"] == "generated"
    assert "writing" in plan.generated["capabilities"]["domains"]


def test_excludes_team_members_and_run_scoped_experts() -> None:
    server = _FakeServer(
        [
            _row("writer", "周报专家", ["writing"]),
            _row("hidden", "临时专家", ["writing"], visibility="run"),
            _row("member", "团队成员", ["writing"]),
            _row("team-1", "团队", [], kind="bao", bao_scope="team"),
        ],
        {"team-1": ["member"]},
    )
    plan = build_plan(server, _USER, "写一份周报")
    assert plan.members[0].agent_id == "writer"
    candidate_ids = {item["agent_id"] for item in plan.candidates}
    assert "hidden" not in candidate_ids
    assert "member" not in candidate_ids


def test_no_signal_asks_the_user() -> None:
    server = _FakeServer(
        [
            _row("coder", "代码专家", ["coding"]),
            _row("ops", "运维专家", ["ops"]),
        ]
    )
    plan = build_plan(server, _USER, "帮我看一下")
    assert plan.needs_target is True
    assert plan.generated is None
