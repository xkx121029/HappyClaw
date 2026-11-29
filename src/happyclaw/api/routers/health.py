"""Liveness probe (no auth)."""

from __future__ import annotations

from typing import Any

from fastapi import APIRouter, Depends

from happyclaw.api.deps import get_server
from happyclaw.infra.selfcheck import StartupSelfCheck
from happyclaw.infra.utils.build_info import dashboard_build_info

router = APIRouter()

# Bumped whenever the phone client's expected API shape changes incompatibly.
# ``dashboard/src/utils/mobileEndpoint.ts`` refuses to connect below its own
# MIN_API_PROTOCOL, so an outdated server fails with a clear version error.
API_PROTOCOL = 2


@router.get("", summary="Health check")
async def health(server: Any = Depends(get_server)) -> dict[str, Any]:
    """Liveness probe: database reachability, user count, and loaded agents. No auth required."""
    bound = server.database_bound
    users = server.user_manager.count() if server.user_manager is not None else 0
    agents = (
        len(server.app_runtime.agent_registry.list_rows()) if server.app_runtime is not None else 0
    )
    channels: list[dict[str, Any]] = []
    runtime = getattr(server, "app_runtime", None)
    gateway = getattr(runtime, "gateway", None) if runtime is not None else None
    report = getattr(gateway, "channel_health", None)
    if callable(report):
        channels = report()
    return {
        "ok": True,
        "api_protocol": API_PROTOCOL,
        "started_at": server._started_at,
        "db": bound,
        "users_loaded": users,
        "agents_running": agents,
        "channels": channels,
        # Which frontend is inside this install: git commit + dashboard build
        # time + sha256 of index.html (written by scripts/packaging).
        "build": dashboard_build_info() or {},
    }


@router.get("/selfcheck", summary="Startup self-check (Chinese summary)")
async def selfcheck(server: Any = Depends(get_server)) -> dict[str, Any]:
    """Run a non-destructive self-check and return a Chinese summary.

    Checks: database, home directory, backup directory, configured model
    providers (credentials masked), and free disk space.
    """
    assert server.services is not None
    checker = StartupSelfCheck(
        paths=server.paths,
        db_pool=server.services.db,
        providers_provider=server.services.provider_repo,
    )
    return checker.run().to_dict()
