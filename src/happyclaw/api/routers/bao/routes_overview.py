from __future__ import annotations

from typing import Any

from fastapi import APIRouter, Depends, Query

from happyclaw.api.deps import current_user, get_server
from happyclaw.api.routers.bao.constants import DEFAULT_SESSION_LIMIT, MAX_SESSION_LIMIT
from happyclaw.api.routers.bao.snapshot import _overview_payload

router = APIRouter()


@router.get("/overview", summary="Bao cross-project overview")
async def get_overview(
    session_limit: int = Query(DEFAULT_SESSION_LIMIT, ge=1, le=MAX_SESSION_LIMIT),
    user: Any = Depends(current_user),
    server: Any = Depends(get_server),
) -> dict[str, Any]:
    """Aggregate projects, agent state and live conversation state for Bao."""
    return _overview_payload(server, user, session_limit)
