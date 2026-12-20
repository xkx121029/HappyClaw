"""HTTP surface for the DSH compatibility adapter.

Mounted at ``/api/dsh-compat``. Every route is inert while the switch is off:
``/status`` reports ``enabled: false`` and control routes answer 503 with a
stable code instead of spawning anything.
"""

from __future__ import annotations

import asyncio
from typing import Any

from fastapi import APIRouter, Depends, HTTPException, Query, Request
from fastapi.responses import FileResponse, JSONResponse
from pydantic import BaseModel, Field

from happyclaw.api.deps import current_user, get_server
from happyclaw.infra.agents.plugins.backend_scope import resolve_backend
from happyclaw.infra.dsh.compat.client_asset import resolve_client_file, slot_map
from happyclaw.infra.dsh.compat.errors import DshCompatCode, DshCompatError
from happyclaw.infra.dsh.compat.probe import HOST_SLOTS, run_inventory
from happyclaw.infra.dsh.compat.registry import _market_root, get_registry
from happyclaw.infra.dsh.compat.switch import compat_enabled

router = APIRouter(tags=["dsh-compat"])


class UiReportBody(BaseModel):
    plugin_id: str
    state: str = Field(default="unknown")
    error: str = ""


class ToolCallBody(BaseModel):
    arguments: dict[str, Any] = Field(default_factory=dict)


def _error(exc: DshCompatError, status: int = 409) -> HTTPException:
    return HTTPException(status_code=status, detail=exc.to_dict())


def _require_enabled() -> None:
    if not compat_enabled():
        raise HTTPException(
            status_code=503,
            detail={
                "code": DshCompatCode.DISABLED.value,
                "message": "DSH compatibility adapter is disabled (set HAPPYCLAW_DSH_COMPAT=1)",
            },
        )


def _require_plugin(plugin_id: str):
    state = get_registry().state(plugin_id)
    if state is None:
        raise HTTPException(
            status_code=404,
            detail={"code": DshCompatCode.ENTRY_SHAPE.value, "message": f"plugin {plugin_id} is not installed"},
        )
    return state


@router.get("/status")
async def status(
    agent_id: str | None = Query(None),
    thread_id: str | None = Query(None),
    project_id: str | None = Query(None),
    server: Any = Depends(get_server),
    _user: Any = Depends(current_user),
) -> dict[str, Any]:
    """Registry state plus the backend mode resolved for the given scope."""

    payload = get_registry().status()
    services = getattr(server, "services", None)
    if services is not None:
        payload["backend"] = resolve_backend(
            services.settings_repo,
            agent_id=agent_id,
            thread_id=thread_id,
            project_id=project_id,
        ).to_dict()
    payload["allowed_plugins"] = [
        item.get("plugin_id")
        for item in payload.get("plugins") or []
        if isinstance(item, dict) and item.get("allowed")
    ]
    return payload


@router.post("/refresh")
async def refresh(_user: Any = Depends(current_user)) -> dict[str, Any]:
    _require_enabled()
    await asyncio.to_thread(get_registry().refresh, force=True)
    return get_registry().status()


@router.post("/{plugin_id}/start")
async def start(plugin_id: str, _user: Any = Depends(current_user)) -> dict[str, Any]:
    _require_enabled()
    _require_plugin(plugin_id)
    try:
        state = await asyncio.to_thread(get_registry().start, plugin_id)
    except DshCompatError as exc:
        raise _error(exc) from exc
    return state.to_dict()


@router.post("/{plugin_id}/stop")
async def stop(plugin_id: str, _user: Any = Depends(current_user)) -> dict[str, Any]:
    _require_enabled()
    _require_plugin(plugin_id)
    state = await asyncio.to_thread(get_registry().stop, plugin_id)
    return state.to_dict()


@router.post("/report")
async def report(body: UiReportBody, _user: Any = Depends(current_user)) -> dict[str, Any]:
    get_registry().report_ui(body.plugin_id, body.state, body.error)
    return {"ok": True}


@router.get("/slots")
async def slots(_user: Any = Depends(current_user)) -> dict[str, Any]:
    return {"host_slots": list(HOST_SLOTS), "map": slot_map()}


@router.get("/plugin-data/{native_id}/{file_path:path}")
async def plugin_data(native_id: str, file_path: str, _user: Any = Depends(current_user)):
    """Read-only view of a plugin's data dir (attachments, settings)."""

    from happyclaw.infra.dsh.compat.host_api import native_id as sanitize_native
    from happyclaw.infra.dsh.compat.host_api import plugin_data_dir

    if sanitize_native(f"dsh:{native_id}") != native_id:
        raise HTTPException(status_code=404, detail={"code": "HOST_ATTACHMENT_NOT_FOUND"})
    root = plugin_data_dir(f"dsh:{native_id}").resolve()
    target = (root / file_path).resolve()
    try:
        target.relative_to(root)
    except ValueError:
        raise HTTPException(status_code=404, detail={"code": "HOST_ATTACHMENT_NOT_FOUND"}) from None
    if not target.is_file():
        raise HTTPException(status_code=404, detail={"code": "HOST_ATTACHMENT_NOT_FOUND"})
    return FileResponse(target)


@router.get("/inventory")
async def inventory(_user: Any = Depends(current_user)) -> dict[str, Any]:
    report = await asyncio.to_thread(
        run_inventory,
        [_market_root()],
        dynamic=False,
    )
    return report


@router.post("/{plugin_id}/tools/{tool_name}")
async def call_tool(
    plugin_id: str,
    tool_name: str,
    body: ToolCallBody,
    _user: Any = Depends(current_user),
) -> dict[str, Any]:
    _require_enabled()
    _require_plugin(plugin_id)
    try:
        result = await asyncio.to_thread(
            get_registry().call_tool, plugin_id, tool_name, body.arguments
        )
    except DshCompatError as exc:
        raise _error(exc) from exc
    return result


@router.get("/ui/{native_id}/client.js")
async def client_js(native_id: str, _user: Any = Depends(current_user)):
    state = get_registry().state(f"dsh:{native_id}")
    if state is None:
        raise HTTPException(status_code=404, detail={"code": "ENTRY_SHAPE", "message": "unknown plugin"})
    if not state.allowed:
        raise HTTPException(
            status_code=403,
            detail={"code": DshCompatCode.NOT_ALLOWED.value, "message": "plugin is not in the allow list"},
        )
    rel = state.client.entry
    path = resolve_client_file(state.package_dir, rel) if rel else None
    if path is None:
        raise HTTPException(
            status_code=404,
            detail={"code": state.client.code, "message": "client entry is missing or not servable"},
        )
    return FileResponse(path, media_type="text/javascript; charset=utf-8")


@router.api_route("/route/{plugin_id}/{path:path}", methods=["GET", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"])
async def proxy(plugin_id: str, path: str, request: Request, _user: Any = Depends(current_user)):
    _require_enabled()
    _require_plugin(plugin_id)
    raw = await request.body()
    headers = {key.lower(): value for key, value in request.headers.items()}
    try:
        result = await asyncio.to_thread(
            get_registry().dispatch_http,
            plugin_id,
            method=request.method,
            path=f"/{path}",
            headers=headers,
            body=raw.decode("utf-8", errors="replace"),
        )
    except DshCompatError as exc:
        raise _error(exc, status=502) from exc
    return JSONResponse(
        content=result.get("body", ""),
        status_code=int(result.get("status") or 200),
        headers=result.get("headers") or {},
    )


__all__ = ["router"]
