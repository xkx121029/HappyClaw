"""Expert capability registry API."""

from __future__ import annotations

import json
from typing import Any, Literal

from fastapi import APIRouter, Depends
from pydantic import BaseModel, Field

from happyclaw.api.common.agent import require_agent_row
from happyclaw.api.deps import current_user, get_server
from happyclaw.infra.agents.capabilities import capabilities_for_row, normalize_capabilities
from happyclaw.infra.agents.promotion import (
    scan_demotions,
    scan_promotions,
    set_visibility,
)
from happyclaw.infra.errors import ErrorCode, HappyClawError

router = APIRouter()


class CapabilitiesBody(BaseModel):
    domains: list[str] = Field(default_factory=list)
    tools: list[str] = Field(default_factory=list)
    skills: list[str] = Field(default_factory=list)
    model_tier: Literal["cheap", "standard", "strong"] = "standard"
    io: dict[str, Any] = Field(default_factory=dict)
    visibility: Literal["library", "run"] | None = None
    origin: str | None = Field(default=None, max_length=32)


def _payload(row: Any) -> dict[str, Any]:
    caps = capabilities_for_row(row)
    return {
        "agent_id": row.agent_id,
        "name": row.name,
        "capabilities": caps,
        "visibility": str(getattr(row, "visibility", "library") or "library"),
        "origin": str(getattr(row, "origin", "manual") or "manual"),
        "kind": str(getattr(row, "kind", "expert") or "expert"),
        "bao_scope": getattr(row, "bao_scope", None),
    }


@router.get("/agents/{agent_id}/capabilities", summary="Read an expert's capabilities")
async def get_capabilities(
    agent_id: str,
    user: Any = Depends(current_user),
    server: Any = Depends(get_server),
) -> dict[str, Any]:
    row = require_agent_row(agent_id, user=user, as_user=None, server=server)
    return _payload(row)


@router.patch("/agents/{agent_id}/capabilities", summary="Update an expert's capabilities")
async def update_capabilities(
    agent_id: str,
    body: CapabilitiesBody,
    user: Any = Depends(current_user),
    server: Any = Depends(get_server),
) -> dict[str, Any]:
    require_agent_row(agent_id, user=user, as_user=None, server=server)
    caps = normalize_capabilities(body.model_dump())
    if not caps["domains"]:
        raise HappyClawError(
            ErrorCode.SLASH_BAD_ARGS,
            "capabilities need at least one domain",
        )
    updates: dict[str, Any] = {"capabilities_json": json.dumps(caps, ensure_ascii=False)}
    if body.visibility is not None:
        updates["visibility"] = body.visibility
    if body.origin is not None:
        updates["origin"] = body.origin
    server.services.agent_repo.update_config(agent_id, **updates)
    updated = server.services.agent_repo.get(agent_id)
    if updated is None:  # pragma: no cover - the row existed a moment ago
        raise HappyClawError(ErrorCode.AGENT_NOT_FOUND, f"agent {agent_id!r} not found")
    return _payload(updated)


@router.post("/agents/{agent_id}/promote", summary="Promote a generated expert")
async def promote_agent(
    agent_id: str,
    user: Any = Depends(current_user),
    server: Any = Depends(get_server),
) -> dict[str, Any]:
    row = require_agent_row(agent_id, user=user, as_user=None, server=server)
    set_visibility(
        server.services.db,
        agent_id,
        visibility="library",
        origin="promoted",
    )
    updated = server.services.agent_repo.get(agent_id)
    return _payload(updated or row)


@router.post("/agents/{agent_id}/demote", summary="Demote an expert back to run scope")
async def demote_agent(
    agent_id: str,
    user: Any = Depends(current_user),
    server: Any = Depends(get_server),
) -> dict[str, Any]:
    row = require_agent_row(agent_id, user=user, as_user=None, server=server)
    set_visibility(
        server.services.db,
        agent_id,
        visibility="run",
        origin="generated",
    )
    updated = server.services.agent_repo.get(agent_id)
    return _payload(updated or row)


@router.post("/agents/promotion/scan", summary="Run promotion and demotion scans")
async def scan_promotion(
    user: Any = Depends(current_user),
    server: Any = Depends(get_server),
) -> dict[str, Any]:
    promoted = scan_promotions(server.services.db, user_id=user.id)
    demoted = scan_demotions(server.services.db, user_id=user.id)
    return {"promoted": promoted, "demoted": demoted}


__all__ = [
    "CapabilitiesBody",
    "demote_agent",
    "get_capabilities",
    "promote_agent",
    "router",
    "scan_promotion",
    "update_capabilities",
]
