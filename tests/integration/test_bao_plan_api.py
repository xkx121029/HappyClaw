"""Integration tests for Bao planning, runs, and one-click team formation."""

from __future__ import annotations

import pytest

from tests.support.auth import create_agent


@pytest.fixture
async def env(env_with_agent):
    yield env_with_agent


async def _set_capabilities(client, auth, agent_id: str, domains: list[str]) -> None:
    r = await client.patch(
        f"/api/agents/{agent_id}/capabilities",
        headers=auth,
        json={
            "domains": domains,
            "tools": [],
            "skills": [],
            "model_tier": "standard",
            "io": {},
        },
    )
    assert r.status_code == 200, r.text


async def test_plan_returns_generated_spec_when_no_expert_matches(env):
    client, _srv, auth, _agent_id = env
    r = await client.post(
        "/api/bao/plan",
        headers=auth,
        json={"text": "翻译一份法语合同", "scope": "global"},
    )
    assert r.status_code == 200, r.text
    plan = r.json()["plan"]
    assert plan["needs_target"] is True
    assert plan["generated"] is not None
    assert plan["generated"]["visibility"] == "run"


async def test_run_executes_a_generated_expert(env):
    client, _srv, auth, _agent_id = env
    plan_r = await client.post(
        "/api/bao/plan",
        headers=auth,
        json={"text": "翻译一份法语合同", "scope": "global"},
    )
    plan = plan_r.json()["plan"]
    r = await client.post(
        "/api/bao/runs",
        headers=auth,
        json={
            "text": "翻译一份法语合同",
            "scope": "global",
            "generated": plan["generated"],
            "plan": plan,
        },
    )
    assert r.status_code == 200, r.text
    run = r.json()["run"]
    assert run["mode"] == "single"
    assert run["status"] in {"running", "done", "failed"}
    listed = await client.get("/api/bao/runs?ack=false", headers=auth)
    assert listed.status_code == 200, listed.text
    assert any(item["run_id"] == run["run_id"] for item in listed.json()["runs"])


async def test_team_from_plan_creates_bao_leader(env):
    client, _srv, auth, first_agent = env
    second_agent = await create_agent(client, auth, name="数据专家")
    await _set_capabilities(client, auth, first_agent, ["writing"])
    await _set_capabilities(client, auth, second_agent, ["data"])

    plan_r = await client.post(
        "/api/bao/plan",
        headers=auth,
        json={
            "text": "写一份报告，同时做数据可视化",
            "scope": "global",
        },
    )
    assert plan_r.status_code == 200, plan_r.text
    plan = plan_r.json()["plan"]
    assert plan["mode"] == "team"
    assert len(plan["members"]) >= 2

    r = await client.post(
        "/api/bao/teams/from-plan",
        headers=auth,
        json={
            "text": "写一份报告，同时做数据可视化",
            "scope": "global",
            "name": "报告小组",
            "members": plan["members"],
            "status": "ephemeral",
            "plan": plan,
        },
    )
    assert r.status_code == 200, r.text
    payload = r.json()
    team = payload["team"]
    assert team["leader_agent_id"] == team["team_id"]
    assert team["status"] == "ephemeral"
    assert len(team["member_ids"]) >= 2
    assert payload["run"]["mode"] == "team"
    assert payload["run"]["team_id"] == team["team_id"]
