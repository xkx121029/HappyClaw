"""Skill enable/disable endpoints (``skills_disabled`` toggle + harness hot-sync)."""

from __future__ import annotations

from typing import Any

from fastapi import Depends

from happyclaw.api.deps import get_server, require_permission
from happyclaw.api.routers.skills.base import router
from happyclaw.api.routers.skills.context import (
    _ctx,
    _persist_disabled,
    _skill_disable_keys,
)
from happyclaw.infra.agents.manager import (
    skills_disabled_set as _disabled_set,
)

# --- enable / disable -------------------------------------------------------


@router.post("/agents/{agent_id}/skills/{name}/enable", status_code=204)
async def enable_skill(
    agent_id: str,
    name: str,
    as_user: int | None = None,
    user: Any = Depends(require_permission("skills")),
    server: Any = Depends(get_server),
) -> None:
    ctx = await _ctx(agent_id, user=user, as_user=as_user, server=server)
    disabled = _disabled_set(ctx.config)
    keys = await _skill_disable_keys(ctx, name)
    if disabled & keys:
        disabled -= keys
        await _persist_disabled(server, agent_id, disabled)


@router.post("/agents/{agent_id}/skills/{name}/disable", status_code=204)
async def disable_skill(
    agent_id: str,
    name: str,
    as_user: int | None = None,
    user: Any = Depends(require_permission("skills")),
    server: Any = Depends(get_server),
) -> None:
    ctx = await _ctx(agent_id, user=user, as_user=as_user, server=server)
    disabled = _disabled_set(ctx.config)
    disabled |= await _skill_disable_keys(ctx, name)
    await _persist_disabled(server, agent_id, disabled)
