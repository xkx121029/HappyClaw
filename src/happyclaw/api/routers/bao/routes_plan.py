"""Bao planning and run endpoints.

``/plan`` is read-only: it scores experts by capability and returns a single or
team plan. ``/runs`` executes a plan, ``/teams/from-plan`` creates a runtime
team with Bao as leader, and ``/runs/*`` is the unified inbox ledger.
"""

from __future__ import annotations

import time
from typing import Any

from fastapi import APIRouter, Depends, Query

from happyclaw.api.deps import current_user, get_server
from happyclaw.api.routers.bao.models import (
    BaoPlanBody,
    BaoRunAckBody,
    BaoRunBody,
    BaoTeamFromPlanBody,
)
from happyclaw.api.routers.bao.routes_dispatch import _dispatch_core
from happyclaw.infra.agents.teams import BAO_KIND, BAO_SCOPE_TEAM, TEAM_TEMPLATE_NAME
from happyclaw.infra.bao.planner import build_plan
from happyclaw.infra.errors import ErrorCode, HappyClawError

router = APIRouter()


def _project_id(body: Any) -> str | None:
    return body.project_key if body.scope == "project" else None


def _member_ids(members: list[dict[str, Any]]) -> list[str]:
    out: list[str] = []
    for item in members:
        agent_id = str(item.get("agent_id") or "").strip()
        if agent_id and agent_id not in out:
            out.append(agent_id)
    return out


async def _create_generated_expert(
    server: Any,
    user: Any,
    spec: dict[str, Any],
    text: str,
) -> Any:
    registry = server.app_runtime.agent_registry
    # ``AgentCreateSpec`` pulls the harness/model stack; keep it off the boot path.
    from happyclaw.infra.agents.manager import AgentCreateSpec  # noqa: PLC0415

    caps = spec.get("capabilities") if isinstance(spec, dict) else None
    row = await registry.create(
        AgentCreateSpec(
            name=str(spec.get("name") or "任务专家")[:80],
            user_id=user.id,
            description=str(spec.get("description") or text)[:400],
            template_name=str(spec.get("template_name") or "default"),
            default_model=spec.get("default_model"),
            kind="expert",
            capabilities=caps if isinstance(caps, dict) else None,
            visibility="run",
            origin="generated",
        )
    )
    return row


async def _create_team(
    server: Any,
    user: Any,
    *,
    name: str,
    member_ids: list[str],
    status: str,
) -> tuple[Any, Any]:
    registry = server.app_runtime.agent_registry
    teams = registry.teams
    validated = teams.validate_member_ids(user, member_ids)
    from happyclaw.infra.agents.manager import AgentCreateSpec  # noqa: PLC0415

    row = await registry.create(
        AgentCreateSpec(
            name=name[:120],
            user_id=user.id,
            description="由宝按需求一键组建的临时团队",
            kind=BAO_KIND,
            bao_scope=BAO_SCOPE_TEAM,
            template_name=TEAM_TEMPLATE_NAME,
            icon_name="users",
            member_ids=validated,
            mcp_servers=[],
        )
    )
    team = teams.ensure_team_row(row, validated, status=status)
    return row, team


@router.post("/plan", summary="Turn a requirement into a single or team plan")
async def plan_task(
    body: BaoPlanBody,
    user: Any = Depends(current_user),
    server: Any = Depends(get_server),
) -> dict[str, Any]:
    plan = build_plan(
        server,
        user,
        body.text,
        scope=body.scope,
        project_key=body.project_key,
        allow_generated=body.allow_generated,
    )
    return {"plan": plan.to_dict(), "updated_at": int(time.time())}


@router.post("/runs", summary="Execute a plan with one expert")
async def create_run(
    body: BaoRunBody,
    user: Any = Depends(current_user),
    server: Any = Depends(get_server),
) -> dict[str, Any]:
    assert server.app_runtime is not None  # noqa: S101
    plan = body.plan if isinstance(body.plan, dict) else {}
    agent_id = (body.agent_id or "").strip()
    if not agent_id:
        members = plan.get("members") if isinstance(plan.get("members"), list) else []
        if members and isinstance(members[0], dict):
            agent_id = str(members[0].get("agent_id") or "").strip()
    if not agent_id and body.generated:
        row = await _create_generated_expert(server, user, body.generated, body.text)
        agent_id = row.agent_id
    if not agent_id:
        raise HappyClawError(ErrorCode.SLASH_BAD_ARGS, "a run needs a target expert")

    run_repo = server.services.run_repo
    run = run_repo.create(
        user_id=user.id,
        requirement=body.text,
        scope=body.scope,
        project_id=_project_id(body),
        mode="single",
        plan=plan,
        status="running",
    )
    try:
        dispatch = await _dispatch_core(
            server,
            user,
            agent_id=agent_id,
            thread_id=body.thread_id,
            text=body.text,
            route_reason=plan,
            source="run",
            run_id=run.run_id,
        )
    except Exception as exc:
        run_repo.update_status(run.run_id, "failed", error_text=str(exc)[:200])
        raise
    return {
        "run": run_repo.get(run.run_id).to_dict(),
        "dispatch": dispatch,
    }


@router.post("/teams/from-plan", summary="Create a runtime team from a plan")
async def create_team_from_plan(
    body: BaoTeamFromPlanBody,
    user: Any = Depends(current_user),
    server: Any = Depends(get_server),
) -> dict[str, Any]:
    assert server.app_runtime is not None  # noqa: S101
    member_ids = _member_ids(body.members)
    if len(member_ids) < 2:
        raise HappyClawError(
            ErrorCode.TEAM_MEMBERS_TOO_FEW,
            "a plan needs at least two experts to form a team",
        )
    plan = body.plan if isinstance(body.plan, dict) else {}
    roles = {
        str(item.get("agent_id")): str(item.get("role") or "member")
        for item in body.members
        if isinstance(item, dict) and item.get("agent_id")
    }
    name = (body.name or "").strip() or "临时团队"

    run_repo = server.services.run_repo
    run = run_repo.create(
        user_id=user.id,
        requirement=body.text,
        scope=body.scope,
        project_id=_project_id(body),
        mode="team",
        plan=plan,
        status="planning",
    )
    try:
        row, team = await _create_team(
            server,
            user,
            name=name,
            member_ids=member_ids,
            status=body.status,
        )
        server.services.team_repo.replace_members(row.agent_id, member_ids, roles=roles)
        server.services.team_repo.create(
            team_id=row.agent_id,
            user_id=user.id,
            name=name,
            leader_agent_id=row.agent_id,
            status=body.status,
            origin_run_id=run.run_id,
        )
        run_repo.attach_team(run.run_id, row.agent_id)
        run_repo.update_status(run.run_id, "running")
        dispatch = await _dispatch_core(
            server,
            user,
            agent_id=row.agent_id,
            thread_id=None,
            text=body.text,
            route_reason=plan,
            source="run",
            run_id=run.run_id,
        )
    except Exception as exc:
        run_repo.update_status(run.run_id, "failed", error_text=str(exc)[:200])
        raise
    return {
        "run": run_repo.get(run.run_id).to_dict(),
        "team": server.app_runtime.agent_registry.teams.team_payload(row),
        "dispatch": dispatch,
    }


@router.get("/runs", summary="Unified run ledger")
async def list_runs(
    limit: int = Query(50, ge=1, le=200),
    ack: bool = Query(True),
    user: Any = Depends(current_user),
    server: Any = Depends(get_server),
) -> dict[str, Any]:
    assert server.app_runtime is not None  # noqa: S101
    try:
        from happyclaw.infra.agents.promotion import scan_promotions  # noqa: PLC0415

        scan_promotions(server.services.db, user_id=user.id)
    except Exception:  # noqa: BLE001 - the ledger must render even if the scan fails
        pass
    repo = server.services.run_repo
    hub = server.app_runtime.gateway.ws_hub
    repo.reconcile_interrupted(
        user_id=user.id,
        active_thread_ids=hub.active_thread_ids,
    )
    rows = repo.list_for_user(user.id, limit=limit)
    if ack:
        terminal = [row.run_id for row in rows if row.status in ("done", "failed")]
        repo.acknowledge(user.id, terminal)
    return {
        "updated_at": int(time.time()),
        "runs": [row.to_dict() for row in rows],
        "unread": repo.count_unread(user.id),
    }


@router.get("/runs/{run_id}", summary="One run")
async def get_run(
    run_id: str,
    user: Any = Depends(current_user),
    server: Any = Depends(get_server),
) -> dict[str, Any]:
    row = server.services.run_repo.get(run_id)
    if row is None or row.user_id != int(user.id):
        raise HappyClawError(ErrorCode.NOT_FOUND, "run not found")
    return row.to_dict()


@router.post("/runs/ack", summary="Acknowledge finished runs")
async def acknowledge_runs(
    body: BaoRunAckBody,
    user: Any = Depends(current_user),
    server: Any = Depends(get_server),
) -> dict[str, Any]:
    acknowledged = server.services.run_repo.acknowledge(user.id, body.ids)
    return {"ok": True, "acknowledged": acknowledged}


__all__ = [
    "acknowledge_runs",
    "create_run",
    "create_team_from_plan",
    "get_run",
    "list_runs",
    "plan_task",
    "router",
]
