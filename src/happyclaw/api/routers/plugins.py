"""Plugin install and agent tool configuration."""

from __future__ import annotations

import asyncio
import inspect
import json
import logging
import mimetypes
import shutil
import tempfile
import time
from contextlib import suppress
from pathlib import Path
from typing import Any, Literal, cast

from fastapi import APIRouter, Depends, File, Form, Header, Query, Request, UploadFile
from fastapi.encoders import jsonable_encoder
from fastapi.responses import FileResponse, Response
from pydantic import BaseModel, Field

from happyclaw.api.common.agent import assert_agent_owner as _assert_agent_owner
from happyclaw.api.common.upload_limit import read_upload_capped
from happyclaw.api.deps import current_user, get_server, require_permission
from happyclaw.infra.agents.plugins.backend_scope import (
    DEFAULT_PLUGIN_BACKEND,
    PLUGIN_BACKENDS,
    clear_backend,
    dsh_runtime_preference,
    list_backend_overrides,
    resolve_backend,
    set_backend,
    set_dsh_runtime_preference,
)
from happyclaw.infra.agents.plugins.constants import (
    PLUGIN_UI_API_VERSION,
    PLUGIN_UI_DATA_DOMAINS,
    PLUGIN_UI_EVENTS,
    PLUGIN_UI_HOST_SERVICES,
    PLUGIN_UI_INVOKE_BAD_ARGUMENTS,
    PLUGIN_UI_INVOKE_DEFAULT_TIMEOUT_SECONDS,
    PLUGIN_UI_INVOKE_DISABLED,
    PLUGIN_UI_INVOKE_FAILED,
    PLUGIN_UI_INVOKE_MAX_TIMEOUT_SECONDS,
    PLUGIN_UI_INVOKE_MIN_TIMEOUT_SECONDS,
    PLUGIN_UI_INVOKE_TIMEOUT,
    PLUGIN_UI_INVOKE_TOOL_DENIED,
    PLUGIN_UI_INVOKE_TOOL_NOT_FOUND,
    PLUGIN_UI_MAX_PAGES,
    PLUGIN_UI_PAGES_API_VERSION,
    PLUGIN_UI_SLOTS,
)
from happyclaw.infra.agents.plugins.manager import PluginManager
from happyclaw.infra.agents.plugins.plugin_tool_defaults import (
    agent_plugin_enabled,
    merge_plugins_enabled_settings,
    merge_plugins_tool_settings,
)
from happyclaw.infra.errors import ErrorCode, HappyClawError
from happyclaw.infra.server import HappyClawServer

router = APIRouter(prefix="/plugins", tags=["plugins"])

logger = logging.getLogger(__name__)

_UI_CONTENT_TYPES = {
    ".js": "text/javascript; charset=utf-8",
    ".mjs": "text/javascript; charset=utf-8",
    ".css": "text/css; charset=utf-8",
    ".json": "application/json; charset=utf-8",
    ".map": "application/json; charset=utf-8",
    ".svg": "image/svg+xml",
    ".png": "image/png",
    ".jpg": "image/jpeg",
    ".jpeg": "image/jpeg",
    ".webp": "image/webp",
    ".woff": "font/woff",
    ".woff2": "font/woff2",
    # Plugin data files (reports, exported CSVs).
    ".md": "text/markdown; charset=utf-8",
    ".txt": "text/plain; charset=utf-8",
    ".csv": "text/csv; charset=utf-8",
    ".log": "text/plain; charset=utf-8",
}


class PluginInstallBody(BaseModel):
    url: str = Field(..., description="HTTP(S) URL to a plugin ZIP archive")


class DshSourceBody(BaseModel):
    url: str = Field(..., description="HTTP(S) URL or absolute path to a DSH format-1 index")


class AgentPluginToolBody(BaseModel):
    enabled: bool | None = None
    config: dict[str, Any] | None = None


class AgentPluginToolsPatch(BaseModel):
    """Patch per-agent plugin tool settings under ``config_json.plugins``."""

    plugins: dict[str, dict[str, Any]]


class PluginToolMeta(BaseModel):
    name: str
    description: str | None = None
    config_fields: list[dict[str, Any]] = Field(default_factory=list)


class AgentPluginItem(BaseModel):
    id: str
    version: str | None = None
    name: str | None = None
    kind: str | None = None
    description: str | None = None
    icon: str | None = None
    group: str | None = None
    loaded: bool = False
    global_enabled: bool = True
    agent_enabled: bool = True
    enabled: bool = True
    source: Literal["happyclaw", "dsh"] = "happyclaw"
    state: str | None = None
    reason_code: str | None = None
    tools: list[PluginToolMeta] = Field(default_factory=list)


class PluginBackendPatch(BaseModel):
    """Write or clear one plugin-backend override."""

    scope: Literal["global", "project", "agent", "thread"]
    scope_id: str | None = None
    mode: Literal["happyclaw", "dsh", "fusion"] | None = None


class DshRuntimePatch(BaseModel):
    enabled: bool | None = None


class AgentPluginsResponse(BaseModel):
    plugins: list[AgentPluginItem]


class AgentPluginEnabledPatch(BaseModel):
    enabled: bool


class AgentPluginsPatch(BaseModel):
    plugins: dict[str, AgentPluginEnabledPatch]


def _plugin_manager(server: HappyClawServer) -> PluginManager:
    mgr = server.plugin_manager
    if mgr is None:
        raise HappyClawError(ErrorCode.INTERNAL_ERROR, "plugin manager not initialized")
    return mgr


def _settings_repo(server: HappyClawServer) -> Any:
    services = server.services
    if services is None:
        raise HappyClawError(ErrorCode.INTERNAL_ERROR, "services not initialized")
    return services.settings_repo


def _dsh_rows(server: HappyClawServer) -> list[dict[str, Any]]:
    payload = _plugin_manager(server).list_dsh_installed()
    rows = payload.get("plugins") if isinstance(payload, dict) else None
    return list(rows) if isinstance(rows, list) else []


def _backend_payload(
    server: HappyClawServer,
    *,
    agent_id: str | None = None,
    thread_id: str | None = None,
    project_id: str | None = None,
) -> dict[str, Any]:
    from happyclaw.infra.dsh.compat.switch import compat_enabled, runtime_override  # noqa: PLC0415

    settings = _settings_repo(server)
    if thread_id and not project_id:
        # A conversation may inherit from its project; resolve that here so the
        # selector's "inherited" label shows the real source.
        with suppress(Exception):
            thread = server.services.repos.thread_repo.get(thread_id) if server.services else None
            if thread is not None:
                project_id = str(getattr(thread, "project_id", "") or "") or None
    resolution = resolve_backend(
        settings,
        agent_id=agent_id,
        thread_id=thread_id,
        project_id=project_id,
    )
    return {
        **resolution.to_dict(),
        "available": list(PLUGIN_BACKENDS),
        "default": DEFAULT_PLUGIN_BACKEND,
        "overrides": list_backend_overrides(settings),
        "dsh_runtime": {
            "enabled": compat_enabled(),
            "override": runtime_override(),
            "preference": dsh_runtime_preference(settings),
        },
    }


async def _reload_backend_agents(server: HappyClawServer, agent_id: str | None = None) -> None:
    runtime = server.app_runtime
    if runtime is None:
        return
    if agent_id:
        await runtime.agent_registry.reload(agent_id)
    else:
        await runtime.agent_registry.reload_all()


@router.get("/backend", summary="Resolve the effective plugin backend")
async def get_plugin_backend(
    agent_id: str | None = Query(None),
    thread_id: str | None = Query(None),
    project_id: str | None = Query(None),
    server: HappyClawServer = Depends(get_server),
    _user: Any = Depends(current_user),
) -> dict[str, Any]:
    """Thread > agent > project > global > default, with the winning source."""

    return _backend_payload(
        server,
        agent_id=agent_id,
        thread_id=thread_id,
        project_id=project_id,
    )


@router.put("/backend", summary="Write or clear a plugin-backend override")
async def put_plugin_backend(
    body: PluginBackendPatch,
    server: HappyClawServer = Depends(get_server),
    _user: Any = Depends(require_permission("plugins")),
) -> dict[str, Any]:
    settings = _settings_repo(server)
    if body.scope != "global" and not str(body.scope_id or "").strip():
        raise HappyClawError(
            ErrorCode.PLUGIN_TOOL_BAD_ARGUMENTS,
            f"scope_id is required for scope {body.scope!r}",
        )
    if body.mode is None:
        clear_backend(settings, scope=body.scope, scope_id=body.scope_id)
    else:
        set_backend(settings, scope=body.scope, mode=body.mode, scope_id=body.scope_id)
    if body.scope == "agent" and body.scope_id:
        await _reload_backend_agents(server, body.scope_id)
    elif body.scope == "global":
        await _reload_backend_agents(server)
    return _backend_payload(
        server,
        agent_id=body.scope_id if body.scope == "agent" else None,
        thread_id=body.scope_id if body.scope == "thread" else None,
        project_id=body.scope_id if body.scope == "project" else None,
    )


@router.get("/dsh/runtime", summary="Read the DSH runtime switch")
async def get_dsh_runtime(
    server: HappyClawServer = Depends(get_server),
    _user: Any = Depends(current_user),
) -> dict[str, Any]:
    return cast("dict[str, Any]", _backend_payload(server)["dsh_runtime"])


@router.put("/dsh/runtime", summary="Enable or disable the DSH runtime")
async def put_dsh_runtime(
    body: DshRuntimePatch,
    server: HappyClawServer = Depends(get_server),
    _user: Any = Depends(require_permission("plugins")),
) -> dict[str, Any]:
    from happyclaw.infra.dsh.compat.switch import set_runtime_override  # noqa: PLC0415

    settings = _settings_repo(server)
    set_dsh_runtime_preference(settings, body.enabled)
    if body.enabled is not None:
        set_runtime_override(bool(body.enabled))
    from happyclaw.infra.dsh.compat.registry import get_registry  # noqa: PLC0415

    registry = get_registry()
    if body.enabled is False:
        # Turning the runtime off must also stop live Node processes; a cached
        # ``allowed`` flag alone would leave them running until the next TTL.
        for state in registry.refresh(force=True):
            if state.runtime is not None:
                registry.stop(state.plugin_id)
    else:
        registry.refresh(force=True)
    await _reload_backend_agents(server)
    return cast("dict[str, Any]", _backend_payload(server)["dsh_runtime"])


@router.get("/unified", summary="List HappyClaw and DSH plugins in one shape")
async def list_unified_plugins(
    agent_id: str | None = Query(None),
    server: HappyClawServer = Depends(get_server),
    _user: Any = Depends(current_user),
) -> dict[str, Any]:
    """Merge both ecosystems for the installed tab without double requests.

    ``source`` tells the UI which badge and actions apply; ``state``/``reason``
    come from the DSH readiness probe, and HappyClaw rows keep their existing
    ``error`` field.
    """

    from happyclaw.infra.dsh.compat.switch import compat_enabled  # noqa: PLC0415

    manager = _plugin_manager(server)
    agent_cfg: dict[str, Any] = {}
    if agent_id and server.app_runtime is not None:
        agent_cfg = server.app_runtime.agent_registry.get_config(agent_id)
    plugins_cfg = agent_cfg.get("plugins") if isinstance(agent_cfg.get("plugins"), dict) else {}

    rows: list[dict[str, Any]] = []
    for plugin in manager.list_installed():
        plugin_id = str(plugin.get("id") or "")
        global_enabled = plugin.get("enabled", True) is not False
        agent_enabled = agent_plugin_enabled(plugins_cfg, plugin_id)
        rows.append(
            {
                **plugin,
                "id": plugin_id,
                "source": "happyclaw",
                "global_enabled": global_enabled,
                "agent_enabled": agent_enabled,
                "enabled": global_enabled and agent_enabled,
            }
        )

    dsh_enabled = compat_enabled()
    from happyclaw.infra.dsh.compat.registry import get_registry  # noqa: PLC0415

    registry = get_registry() if dsh_enabled else None
    for row in _dsh_rows(server):
        plugin_id = str(row.get("plugin_id") or "")
        native_id = plugin_id[4:] if plugin_id.startswith("dsh:") else plugin_id
        runtime_raw = row.get("runtime")
        runtime: dict[str, Any] = runtime_raw if isinstance(runtime_raw, dict) else {}
        agent_enabled = agent_plugin_enabled(plugins_cfg, plugin_id)
        # The browser half of a DSH bundle is a ``__ModuleLoader__`` script the
        # Dashboard mounts through the DSH client bridge. Report it (and the
        # slots it asks for) so the frontend can load it with the host half.
        state = registry.state(plugin_id) if registry is not None else None
        client = state.client if state is not None else None
        client_servable = bool(
            client is not None and client.exists and client.shape == "module-loader"
        )
        rows.append(
            {
                "id": plugin_id,
                "native_id": native_id,
                "source": "dsh",
                "name": row.get("name"),
                "version": row.get("version"),
                "description": row.get("description") or "",
                "versions": row.get("versions") or [],
                "installed": True,
                "global_enabled": dsh_enabled,
                "agent_enabled": agent_enabled,
                "enabled": dsh_enabled and agent_enabled,
                "loaded": runtime.get("status") in ("ready", "loaded", "installed"),
                "state": runtime.get("status"),
                "reason_code": runtime.get("error_code") or row.get("error"),
                "reason": runtime.get("reason") or "",
                "install_dir": row.get("install_dir"),
                "source_url": row.get("source_url"),
                "client_url": (
                    f"/api/dsh-compat/ui/{native_id}/client.js" if client_servable else None
                ),
                "client_code": client.code if client is not None else None,
                "client_slots": list(client.mapped_slots) if client is not None else [],
                "client_unsupported_slots": (
                    list(client.unsupported_slots) if client is not None else []
                ),
            }
        )

    return {
        "backend": _backend_payload(server, agent_id=agent_id),
        "plugins": rows,
    }


@router.get("", summary="List installed plugins")
async def list_plugins(
    server: HappyClawServer = Depends(get_server),
    _user: Any = Depends(current_user),
) -> list[dict[str, Any]]:
    return [
        _with_plugin_visibility(server, item) for item in _plugin_manager(server).list_installed()
    ]


_PLUGIN_UI_SLOT_TITLES = {
    "home.sidebar": "首页右侧栏",
    "chat.messages.top": "聊天页消息列表上方",
    "conversation.view": "逐条消息下方",
    "conversation.input.left": "输入框左侧",
    "conversation.input.overlay": "输入区浮层",
    "settings.section": "设置页区块",
}


@router.get(
    "/ui/capabilities",
    summary="Describe the plugin UI surface contract",
)
async def plugin_ui_capabilities(
    _user: Any = Depends(current_user),
) -> dict[str, Any]:
    """Advertise exactly what v1 can mount and read.

    Plugins and the compatibility layer consume this instead of guessing.
    ``trust.sandboxed`` is always false in v1: the UI entry runs as same-origin
    trusted ESM, not in an iframe.
    """
    return {
        "api_version": PLUGIN_UI_API_VERSION,
        "trust": {
            "model": "same-origin-esm",
            "sandboxed": False,
            "warning": "插件界面与 Dashboard 同源执行，拥有页面权限，不是沙箱；只安装可信来源。",
        },
        "slots": [
            {"id": slot, "title": _PLUGIN_UI_SLOT_TITLES.get(slot, slot)}
            for slot in PLUGIN_UI_SLOTS
        ],
        "data": [
            {
                "domain": "runtime.activity",
                "description": "运行中的 Agent/工具计数",
                "refresh_seconds": 3,
            },
            {
                "domain": "sessions.running",
                "description": "运行中或等待用户的会话列表",
                "refresh_seconds": 3,
            },
            {
                "domain": "plugins.installed",
                "description": "已安装插件摘要",
                "refresh_seconds": 10,
            },
            {
                "domain": "host.context",
                "description": "语言、主题与当前时间",
                "refresh_seconds": None,
            },
        ],
        "events": [
            {"name": "session.started", "description": "会话进入运行集合"},
            {"name": "session.updated", "description": "运行中会话字段变化"},
            {"name": "session.ended", "description": "会话离开运行集合"},
        ],
        "data_domains": list(PLUGIN_UI_DATA_DOMAINS),
        "event_names": list(PLUGIN_UI_EVENTS),
        "host_services": [dict(row) for row in PLUGIN_UI_HOST_SERVICES],
        "pages": {
            "api_version": PLUGIN_UI_PAGES_API_VERSION,
            "max_pages": PLUGIN_UI_MAX_PAGES,
            "route": "/plugins/{plugin_id}/{page_id}",
            "description": (
                "插件可在 ui.pages 声明整页，并在 ui.nav 声明侧栏分区；"
                "页面只能调用 ui.invoke.tools 白名单内的工具。"
            ),
        },
        "invoke": {
            "endpoint": "/api/plugins/{plugin_id}/tools/{tool_name}",
            "content_types": ["application/json", "multipart/form-data"],
            "max_timeout_seconds": PLUGIN_UI_INVOKE_MAX_TIMEOUT_SECONDS,
            "file_fields": "multipart 文件字段以 <field>_path 传给工具（宿主持有临时文件）",
            "data_endpoint": "/api/plugins/{plugin_id}/data/{path}",
        },
    }


@router.get(
    "/dsh-installed",
    summary="List DSH bundles installed from the DSH plugin market",
)
async def list_dsh_installed(
    server: HappyClawServer = Depends(get_server),
    _user: Any = Depends(require_permission("plugins")),
) -> dict[str, Any]:
    """Show market-installed DSH bundles on the installed tab.

    These live under the DSH market root rather than ``~/.happyclaw/plugins``, so
    the installed list cannot see them through :meth:`list_installed`. Reading
    the ledger locally keeps the tab honest even when the catalog is offline.
    """

    return await asyncio.to_thread(_plugin_manager(server).list_dsh_installed)


@router.post("/reload", summary="Reload plugins from disk (admin)")
async def reload_plugins(
    server: HappyClawServer = Depends(get_server),
    _user: Any = Depends(require_permission("plugins")),
) -> dict[str, Any]:
    """Re-read ``~/.happyclaw/plugins`` into the process registry and reload agents.

    Use after a CLI ``happyclaw plugin install`` while ``happyclaw run`` is already up —
    disk install does not update the running server until reload or restart.
    """
    mgr = _plugin_manager(server)
    loaded = mgr.load_installed(install_deps=True)
    if server.app_runtime is not None:
        await server.refresh_plugin_channels()
        await server.app_runtime.agent_registry.reload_all()
    return {
        "status": "ok",
        "loaded": [
            {
                "id": p.manifest.id,
                "version": p.manifest.version,
                "kind": p.manifest.kind,
            }
            for p in loaded
        ],
    }


@router.post("/install", summary="Install plugin from URL (admin)")
async def install_plugin(
    body: PluginInstallBody,
    server: HappyClawServer = Depends(get_server),
    _user: Any = Depends(require_permission("plugins")),
) -> dict[str, Any]:
    mgr = _plugin_manager(server)
    try:
        loaded = mgr.install_url(body.url)
    except HappyClawError:
        raise
    except Exception as exc:
        raise HappyClawError(
            ErrorCode.PLUGIN_INSTALL_FAILED,
            f"plugin install failed: {exc}",
            details={"reason": str(exc)},
        ) from exc
    if server.app_runtime is not None:
        mgr.load_installed(install_deps=False)
        await server.refresh_plugin_channels()
        await server.app_runtime.agent_registry.reload_all()
    return {
        "id": loaded.manifest.id,
        "version": loaded.manifest.version,
        "name": loaded.manifest.name,
        "kind": loaded.manifest.kind,
    }


@router.post("/upload", summary="Install plugin from an uploaded ZIP (admin)")
async def upload_plugin(
    file: UploadFile = File(...),
    force: bool = Form(default=False),
    server: HappyClawServer = Depends(get_server),
    _user: Any = Depends(require_permission("plugins")),
) -> dict[str, Any]:
    """Install a plugin from a locally-uploaded ZIP archive.

    ``force=True`` overwrites an already-installed plugin with the same id.
    """
    mgr = _plugin_manager(server)
    max_bytes = (
        int(server.services.config.max_upload_bytes)
        if server.services is not None
        else 100 * 1024 * 1024
    )
    raw = await read_upload_capped(
        file,
        max_bytes=max_bytes,
        code=ErrorCode.PLUGIN_INVALID_ARCHIVE,
    )
    if not raw:
        raise HappyClawError(ErrorCode.PLUGIN_INVALID_ARCHIVE, "empty plugin archive")
    try:
        with tempfile.NamedTemporaryFile(suffix=".zip", delete=False) as tmp:
            tmp.write(raw)
            tmp_path = Path(tmp.name)
        try:
            loaded = mgr.install_archive(tmp_path, force=force)
        finally:
            tmp_path.unlink(missing_ok=True)
    except HappyClawError:
        raise
    except Exception as exc:
        raise HappyClawError(
            ErrorCode.PLUGIN_INSTALL_FAILED,
            f"plugin install failed: {exc}",
            details={"reason": str(exc)},
        ) from exc
    if server.app_runtime is not None:
        mgr.load_installed(install_deps=False)
        await server.refresh_plugin_channels()
        await server.app_runtime.agent_registry.reload_all()
    return {
        "id": loaded.manifest.id,
        "version": loaded.manifest.version,
        "name": loaded.manifest.name,
        "kind": loaded.manifest.kind,
    }


@router.get("/market", summary="List marketplace catalog plugins")
async def list_market_plugins(
    accept_language: str | None = Header(default=None),
    server: HappyClawServer = Depends(get_server),
    _user: Any = Depends(require_permission("plugin_market")),
) -> list[dict[str, Any]]:
    """Return the portal marketplace catalog in the caller's language."""
    language = accept_language or "zh"
    return await asyncio.to_thread(_plugin_manager(server).list_market, language)


# -- DSH catalog ---------------------------------------------------------
#
# These routes are registered before ``/market/{plugin_id}/install`` so the
# literal ``dsh`` segment is never captured as an happyclaw plugin id.


async def _reload_agents_for_dsh(server: HappyClawServer) -> None:
    if server.app_runtime is not None:
        await server.app_runtime.agent_registry.reload_all()


@router.get("/market/dsh", summary="List one page of the DSH catalog")
async def list_dsh_market_plugins(
    accept_language: str | None = Header(default=None),
    q: str = Query("", description="Case-insensitive name/description/id search"),
    page: int = Query(1, ge=1),
    page_size: int = Query(50, ge=1, le=200),
    server: HappyClawServer = Depends(get_server),
    _user: Any = Depends(require_permission("plugin_market")),
) -> dict[str, Any]:
    language = accept_language or "zh"
    return await asyncio.to_thread(
        _plugin_manager(server).list_dsh_market,
        language,
        query=q,
        page=page,
        page_size=page_size,
    )


@router.post("/market/dsh/refresh", summary="Re-fetch every DSH index")
async def refresh_dsh_market(
    accept_language: str | None = Header(default=None),
    q: str = Query("", description="Case-insensitive name/description/id search"),
    page: int = Query(1, ge=1),
    page_size: int = Query(50, ge=1, le=200),
    server: HappyClawServer = Depends(get_server),
    _user: Any = Depends(require_permission("plugin_market")),
) -> dict[str, Any]:
    language = accept_language or "zh"
    return await asyncio.to_thread(
        _plugin_manager(server).list_dsh_market,
        language,
        query=q,
        page=page,
        page_size=page_size,
        refresh=True,
    )


@router.get(
    "/dsh/status",
    summary="DSH runtime status: readiness, switches, sources, last failure",
)
async def dsh_status(
    accept_language: str | None = Header(default=None),
    probe: bool = Query(False, description="Re-fetch every DSH index before reporting"),
    server: HappyClawServer = Depends(get_server),
    _user: Any = Depends(require_permission("plugin_market")),
) -> dict[str, Any]:
    """Dedicated DSH state endpoint; the UI does not have to reconstruct it.

    ``probe=false`` reads the last known source health (unknown before the
    first fetch), so a status poll stays local. Only a probe touches network.
    """

    language = accept_language or "zh"
    runtime = getattr(server, "app_runtime", None)
    agent_manager = getattr(runtime, "agent_registry", None)
    return await asyncio.to_thread(
        _plugin_manager(server).dsh_status,
        language=language,
        probe=probe,
        agent_manager=agent_manager,
    )


@router.get(
    "/dsh/progress",
    summary="DSH load progress: phase, dependency install output, probe stage",
)
async def dsh_install_progress(
    plugin_id: str = Query(..., description="Canonical id, e.g. dsh:demo-plugin"),
    server: HappyClawServer = Depends(get_server),
    _user: Any = Depends(require_permission("plugin_market")),
) -> dict[str, Any]:
    """Poll one plugin's install progress while the install request runs.

    ``progress`` is null until a load starts; the record keeps the last outcome
    for the process lifetime so the page can render it after the response too.
    """

    return await asyncio.to_thread(
        _plugin_manager(server).dsh_install_progress, plugin_id
    )


@router.post("/market/dsh/sources", summary="Add a DSH index source")
async def add_dsh_source(
    body: DshSourceBody,
    server: HappyClawServer = Depends(get_server),
    _user: Any = Depends(require_permission("plugin_market")),
) -> dict[str, Any]:
    urls = await asyncio.to_thread(_plugin_manager(server).add_dsh_source, body.url)
    return {"sources": urls}


@router.delete("/market/dsh/sources", summary="Remove a DSH index source")
async def remove_dsh_source(
    url: str = Query(..., description="Exact stored address to remove"),
    server: HappyClawServer = Depends(get_server),
    _user: Any = Depends(require_permission("plugin_market")),
) -> dict[str, Any]:
    urls = await asyncio.to_thread(_plugin_manager(server).remove_dsh_source, url)
    return {"sources": urls}


@router.post("/market/dsh/install", summary="Install a DSH catalog release")
async def install_dsh_market_plugin(
    plugin_id: str = Query(..., description="Canonical id, e.g. dsh:demo-plugin"),
    version: str | None = Query(default=None, description="Exact release version"),
    force: bool = Query(default=False, description="Replace the same release"),
    accept_language: str | None = Header(default=None),
    server: HappyClawServer = Depends(get_server),
    _user: Any = Depends(require_permission("plugin_market")),
) -> dict[str, Any]:
    mgr = _plugin_manager(server)
    language = accept_language or "zh"
    result = await asyncio.to_thread(
        lambda: mgr.install_dsh_market(
            plugin_id,
            version=version,
            force=force,
            language=language,
        )
    )
    await _reload_agents_for_dsh(server)
    return result


@router.post("/market/dsh/upgrade", summary="Upgrade or switch a DSH release")
async def upgrade_dsh_market_plugin(
    plugin_id: str = Query(..., description="Canonical id, e.g. dsh:demo-plugin"),
    version: str | None = Query(default=None, description="Target version"),
    allow_capability_expansion: bool = Query(default=False),
    accept_language: str | None = Header(default=None),
    server: HappyClawServer = Depends(get_server),
    _user: Any = Depends(require_permission("plugin_market")),
) -> dict[str, Any]:
    mgr = _plugin_manager(server)
    language = accept_language or "zh"
    result = await asyncio.to_thread(
        lambda: mgr.upgrade_dsh_market(
            plugin_id,
            version=version,
            allow_capability_expansion=allow_capability_expansion,
            language=language,
        )
    )
    await _reload_agents_for_dsh(server)
    return result


@router.delete("/market/dsh/plugin", summary="Uninstall a DSH catalog release")
async def uninstall_dsh_market_plugin(
    plugin_id: str = Query(..., description="Canonical id, e.g. dsh:demo-plugin"),
    version: str | None = Query(default=None, description="Exact slot; default current"),
    server: HappyClawServer = Depends(get_server),
    _user: Any = Depends(require_permission("plugin_market")),
) -> dict[str, Any]:
    mgr = _plugin_manager(server)
    result = await asyncio.to_thread(
        lambda: mgr.uninstall_dsh_market(plugin_id, version=version)
    )
    await _reload_agents_for_dsh(server)
    return result


@router.post(
    "/market/bundled/{plugin_id}/install",
    summary="Install a bundled catalog plugin (admin)",
)
async def install_bundled_plugin(
    plugin_id: str,
    force: bool = Query(default=False, description="Replace an existing install"),
    server: HappyClawServer = Depends(get_server),
    _user: Any = Depends(require_permission("plugin_market")),
) -> dict[str, Any]:
    """Copy one in-package catalog plugin into ``~/.happyclaw/plugins``.

    No network access and no dependency installation: bundled plugins ship with
    the product. The Dashboard calls this for ``source == "bundled"`` rows.
    """
    mgr = _plugin_manager(server)
    try:
        loaded = await asyncio.to_thread(
            lambda: mgr.install_bundled(plugin_id, force=force)
        )
    except HappyClawError:
        raise
    except Exception as exc:
        raise HappyClawError(
            ErrorCode.PLUGIN_INSTALL_FAILED,
            f"plugin install failed: {exc}",
            details={"reason": str(exc)},
        ) from exc
    if server.app_runtime is not None:
        await server.refresh_plugin_channels()
        await server.app_runtime.agent_registry.reload_all()
    return {
        "id": loaded.manifest.id,
        "version": loaded.manifest.version,
        "name": loaded.manifest.name,
        "kind": loaded.manifest.kind,
        "source": "bundled",
    }


@router.post(
    "/market/{plugin_id}/install",
    summary="Install a plugin from the marketplace (admin)",
)
async def install_market_plugin(
    plugin_id: str,
    version: str | None = Query(
        default=None,
        description=(
            "Catalog release to install. Use latest for the current catalog release. "
            "A different release already on disk is replaced."
        ),
        max_length=41,
        pattern=r"^[A-Za-z0-9][A-Za-z0-9._+-]{0,40}$",
    ),
    force: bool = Query(
        default=False,
        description="Replace an install of the same release.",
    ),
    server: HappyClawServer = Depends(get_server),
    _user: Any = Depends(require_permission("plugin_market")),
) -> dict[str, Any]:
    """Download one catalog release into ``~/.happyclaw/plugins``."""
    mgr = _plugin_manager(server)
    loop = asyncio.get_running_loop()
    try:
        loaded = await loop.run_in_executor(
            None,
            lambda: mgr.install_from_market(plugin_id, version=version, force=force),
        )
    except HappyClawError:
        raise
    except Exception as exc:
        raise HappyClawError(
            ErrorCode.PLUGIN_INSTALL_FAILED,
            f"plugin install failed: {exc}",
            details={"reason": str(exc)},
        ) from exc
    # install_from_market already loads the plugin into the process registry.
    if server.app_runtime is not None:
        await server.refresh_plugin_channels()
        await server.app_runtime.agent_registry.reload_all()
    return {
        "id": loaded.manifest.id,
        "version": loaded.manifest.version,
        "name": loaded.manifest.name,
        "kind": loaded.manifest.kind,
    }


@router.get(
    "/market/{plugin_id}/ui/{file_path:path}",
    summary="Serve a marketplace catalog UI asset",
    response_model=None,
)
async def get_market_plugin_ui_asset(
    plugin_id: str,
    file_path: str,
    server: HappyClawServer = Depends(get_server),
    _user: Any = Depends(require_permission("plugin_market")),
) -> Response:
    target = _plugin_manager(server).resolve_market_ui_file(plugin_id, file_path)
    suffix = target.suffix.lower()
    media_type = _UI_CONTENT_TYPES.get(suffix) or mimetypes.guess_type(target.name)[0]
    return FileResponse(
        path=target,
        media_type=media_type or "application/octet-stream",
        filename=target.name,
        content_disposition_type="inline",
    )


class PluginPatchBody(BaseModel):
    enabled: bool | None = Field(default=None, description="Global enable switch")
    visibility: Literal["all", "groups"] | None = None
    group_ids: list[str] | None = None


def _plugin_group_access(server: HappyClawServer) -> Any:
    from happyclaw.infra.users.groups import GroupAccess

    services = server.services
    if services is None:
        raise HappyClawError(ErrorCode.INTERNAL_ERROR, "services unavailable")
    return GroupAccess(services.repos)


def _with_plugin_visibility(server: HappyClawServer, item: dict[str, Any]) -> dict[str, Any]:
    from happyclaw.infra.users.groups import RESOURCE_PLUGIN

    plugin_id = str(item.get("id") or "")
    if not plugin_id:
        return item
    access = _plugin_group_access(server)
    out = dict(item)
    out.update(access.visibility(RESOURCE_PLUGIN, plugin_id, shared=None))
    return out


@router.patch("/{plugin_id}", summary="Update plugin settings (admin)")
async def patch_plugin(
    plugin_id: str,
    body: PluginPatchBody,
    server: HappyClawServer = Depends(get_server),
    _user: Any = Depends(require_permission("plugins")),
) -> dict[str, Any]:
    """Enable/disable a plugin and/or set who may use it on agents.

    Disabled plugins are unloaded from the process registry so their tools /
    skills / hooks are unavailable to all agents until re-enabled.
    """
    if body.enabled is None and body.visibility is None:
        raise HappyClawError(ErrorCode.FORBIDDEN, "provide enabled and/or visibility", status=400)
    mgr = _plugin_manager(server)
    item: dict[str, Any] | None = None
    if body.enabled is not None:
        item = mgr.set_enabled(plugin_id, body.enabled)
        if server.app_runtime is not None:
            await server.refresh_plugin_channels()
            await server.app_runtime.agent_registry.reload_all()
    if body.visibility is not None:
        from happyclaw.infra.users.groups import RESOURCE_PLUGIN

        _plugin_group_access(server).set_visibility(
            RESOURCE_PLUGIN,
            plugin_id,
            body.visibility,
            body.group_ids,
        )
    if item is None:
        for row in mgr.list_installed():
            if str(row.get("id")) == plugin_id:
                item = row
                break
    if item is None:
        raise HappyClawError(ErrorCode.NOT_FOUND, "plugin not found")
    return _with_plugin_visibility(server, item)


@router.delete("/{plugin_id}", summary="Uninstall plugin (admin)")
async def uninstall_plugin(
    plugin_id: str,
    server: HappyClawServer = Depends(get_server),
    _user: Any = Depends(require_permission("plugins")),
) -> dict[str, str]:
    from happyclaw.infra.users.groups import RESOURCE_PLUGIN

    _plugin_manager(server).uninstall(plugin_id)
    _plugin_group_access(server).clear(RESOURCE_PLUGIN, plugin_id)
    if server.app_runtime is not None:
        await server.refresh_plugin_channels()
        await server.app_runtime.agent_registry.reload_all()
    return {"status": "ok", "id": plugin_id}


@router.get(
    "/{plugin_id}/ui/{file_path:path}",
    summary="Serve an installed plugin UI asset",
    response_model=None,
)
async def get_plugin_ui_asset(
    plugin_id: str,
    file_path: str,
    server: HappyClawServer = Depends(get_server),
    _user: Any = Depends(current_user),
) -> Response:
    """Read-only static files from ``~/.happyclaw/plugins/<id>/`` (typically ``ui/dist/``).

    Authenticated users only. Paths are traversal-checked in ``PluginManager``.
    """
    target = _plugin_manager(server).resolve_ui_file(plugin_id, file_path)
    suffix = target.suffix.lower()
    media_type = _UI_CONTENT_TYPES.get(suffix) or mimetypes.guess_type(target.name)[0]
    return FileResponse(
        path=target,
        media_type=media_type or "application/octet-stream",
        filename=target.name,
        content_disposition_type="inline",
    )


@router.get(
    "/{plugin_id}/data/{file_path:path}",
    summary="Read a plugin data file (reports, exports)",
    response_model=None,
)
async def get_plugin_data_file(
    plugin_id: str,
    file_path: str,
    server: HappyClawServer = Depends(get_server),
    _user: Any = Depends(current_user),
) -> Response:
    """Read-only access to ``<plugin-data>/<id>/`` with a suffix allow-list.

    Credentials and staging state live in the same tree, so only document and
    image suffixes are served.
    """
    target = _plugin_manager(server).resolve_data_file(plugin_id, file_path)
    media_type = _UI_CONTENT_TYPES.get(target.suffix.lower()) or mimetypes.guess_type(
        target.name
    )[0]
    return FileResponse(
        path=target,
        media_type=media_type or "application/octet-stream",
        filename=target.name,
        content_disposition_type="inline",
    )


def _plugin_row(server: HappyClawServer, plugin_id: str) -> dict[str, Any]:
    for row in _plugin_manager(server).list_installed():
        if str(row.get("id")) == plugin_id:
            return row
    raise HappyClawError(ErrorCode.NOT_FOUND, f"plugin {plugin_id!r} not found")


def _invoke_timeout(row: dict[str, Any]) -> float:
    ui = row.get("ui")
    invoke = ui.get("invoke") if isinstance(ui, dict) else None
    raw = invoke.get("timeout_seconds") if isinstance(invoke, dict) else None
    if raw is None:
        return PLUGIN_UI_INVOKE_DEFAULT_TIMEOUT_SECONDS
    try:
        timeout = float(raw)
    except (TypeError, ValueError):
        return PLUGIN_UI_INVOKE_DEFAULT_TIMEOUT_SECONDS
    return max(
        PLUGIN_UI_INVOKE_MIN_TIMEOUT_SECONDS,
        min(timeout, PLUGIN_UI_INVOKE_MAX_TIMEOUT_SECONDS),
    )


def _coerce_invoke_payload(raw: Any) -> dict[str, Any]:
    """Accept ``{args: {...}}``, a plain object, or nothing."""
    if raw is None:
        return {}
    if not isinstance(raw, dict):
        raise HappyClawError(
            ErrorCode.PLUGIN_TOOL_BAD_ARGUMENTS,
            "invoke payload must be a JSON object",
        )
    nested = raw.get("args")
    if isinstance(nested, dict):
        merged = {key: value for key, value in raw.items() if key != "args"}
        merged.update(nested)
        return merged
    return dict(raw)


async def _read_invoke_payload(
    request: Request,
    server: HappyClawServer,
) -> tuple[dict[str, Any], Path | None]:
    """Parse JSON or multipart, materializing uploads into a temp directory.

    Multipart file fields are handed to the tool as ``<field>_path``; the
    caller removes the temp directory once the tool returns.
    """
    content_type = (request.headers.get("content-type") or "").lower()
    if not content_type.startswith("multipart/form-data"):
        try:
            body = await request.json() if request.headers.get("content-length") else None
        except Exception as exc:
            raise HappyClawError(
                ErrorCode.PLUGIN_TOOL_BAD_ARGUMENTS,
                f"invalid JSON payload: {exc}",
            ) from exc
        return _coerce_invoke_payload(body), None

    max_bytes = (
        int(server.services.config.max_upload_bytes)
        if server.services is not None
        else 100 * 1024 * 1024
    )
    form = await request.form()
    kwargs: dict[str, Any] = {}
    tmp_root: Path | None = None
    try:
        for key, value in form.multi_items():
            filename = getattr(value, "filename", None)
            if filename is not None and hasattr(value, "read"):
                if tmp_root is None:
                    tmp_root = Path(tempfile.mkdtemp(prefix="happyclaw-plugin-invoke-"))
                safe_name = Path(str(filename) or str(key)).name or str(key)
                target = tmp_root / f"{key}-{safe_name}"
                target.write_bytes(
                    await read_upload_capped(
                        value,
                        max_bytes=max_bytes,
                        code=ErrorCode.PLUGIN_TOOL_BAD_ARGUMENTS,
                    )
                )
                kwargs[f"{key}_path"] = str(target)
            else:
                kwargs[str(key)] = value
    except Exception:
        if tmp_root is not None:
            shutil.rmtree(tmp_root, ignore_errors=True)
        raise
    nested = kwargs.pop("args", None)
    if isinstance(nested, str) and nested.strip():
        try:
            kwargs.update(_coerce_invoke_payload(json.loads(nested)))
        except json.JSONDecodeError as exc:
            raise HappyClawError(
                ErrorCode.PLUGIN_TOOL_BAD_ARGUMENTS,
                f"invalid args JSON: {exc}",
            ) from exc
    return kwargs, tmp_root


@router.post(
    "/{plugin_id}/tools/{tool_name}",
    summary="Invoke one plugin tool declared in ui.invoke",
)
async def invoke_plugin_tool(
    plugin_id: str,
    tool_name: str,
    request: Request,
    server: HappyClawServer = Depends(get_server),
    _user: Any = Depends(current_user),
) -> dict[str, Any]:
    """Call a plugin tool from its own page.

    The allow-list in ``plugin.yaml`` → ``ui.invoke.tools`` is the boundary: a
    plugin page may only reach the tools its manifest declares. Tool failures
    are returned as ``{ok: false, ...}`` so the page can render them; transport
    and permission problems raise typed errors.
    """
    from happyclaw_harness.plugins import PluginRegistry

    row = _plugin_row(server, plugin_id)
    if row.get("error"):
        raise HappyClawError(ErrorCode.NOT_FOUND, f"plugin {plugin_id!r} is not loadable")
    if row.get("enabled") is False:
        raise HappyClawError(
            ErrorCode.PLUGIN_TOOL_FORBIDDEN,
            "plugin is disabled",
            details={"code": PLUGIN_UI_INVOKE_DISABLED},
        )
    ui = row.get("ui") if isinstance(row.get("ui"), dict) else {}
    invoke = ui.get("invoke") if isinstance(ui, dict) else None
    allowed = set((invoke or {}).get("tools") or []) if isinstance(invoke, dict) else set()
    if tool_name not in allowed:
        raise HappyClawError(
            ErrorCode.PLUGIN_TOOL_FORBIDDEN,
            f"tool {tool_name!r} is not exposed by plugin {plugin_id!r}",
            details={"code": PLUGIN_UI_INVOKE_TOOL_DENIED},
        )
    loaded = PluginRegistry().get(plugin_id)
    registration = None
    if loaded is not None:
        registration = next((t for t in loaded.tools if t.name == tool_name), None)
    if registration is None:
        raise HappyClawError(
            ErrorCode.NOT_FOUND,
            f"tool {tool_name!r} is not registered (plugin may be unloading)",
            details={"code": PLUGIN_UI_INVOKE_TOOL_NOT_FOUND},
        )

    kwargs, tmp_root = await _read_invoke_payload(request, server)
    timeout = _invoke_timeout(row)
    started = time.perf_counter()
    try:
        try:
            if inspect.iscoroutinefunction(registration.fn):
                result = await asyncio.wait_for(registration.fn(**kwargs), timeout)
            else:
                result = await asyncio.wait_for(
                    asyncio.to_thread(registration.fn, **kwargs),
                    timeout,
                )
        except TimeoutError as exc:
            raise HappyClawError(
                ErrorCode.PLUGIN_TOOL_TIMEOUT,
                f"tool {tool_name!r} timed out after {timeout:.0f}s",
                details={"code": PLUGIN_UI_INVOKE_TIMEOUT, "timeout_seconds": timeout},
            ) from exc
        except TypeError as exc:
            raise HappyClawError(
                ErrorCode.PLUGIN_TOOL_BAD_ARGUMENTS,
                f"invalid arguments for {tool_name!r}: {exc}",
                details={"code": PLUGIN_UI_INVOKE_BAD_ARGUMENTS, "arguments": sorted(kwargs)},
            ) from exc
        except HappyClawError as exc:
            return {
                "ok": False,
                "code": str(exc.code),
                "message": exc.message,
                "details": exc.details,
                "duration_ms": round((time.perf_counter() - started) * 1000),
            }
        except Exception as exc:
            logger.warning(
                "plugin tool %s/%s failed: %s",
                plugin_id,
                tool_name,
                exc,
                exc_info=True,
            )
            raise HappyClawError(
                ErrorCode.PLUGIN_TOOL_FAILED,
                f"tool {tool_name!r} failed: {exc}",
                details={"code": PLUGIN_UI_INVOKE_FAILED},
            ) from exc
    finally:
        if tmp_root is not None:
            shutil.rmtree(tmp_root, ignore_errors=True)
    return {
        "ok": True,
        "data": jsonable_encoder(result),
        "duration_ms": round((time.perf_counter() - started) * 1000),
    }


def _agent_row_and_config(    server: HappyClawServer,
    agent_id: str,
    user: Any,
) -> tuple[Any, dict[str, Any]]:
    runtime = server.app_runtime
    assert runtime is not None
    registry = runtime.agent_registry
    row = registry.get_row(agent_id)
    if row is None:
        raise HappyClawError(ErrorCode.AGENT_NOT_FOUND, f"agent {agent_id!r} not found")
    _assert_agent_owner(row, user)
    return row, registry.get_config(agent_id)


def _agent_plugins_response(
    server: HappyClawServer,
    agent_cfg: dict[str, Any],
    *,
    user: Any,
) -> AgentPluginsResponse:
    from happyclaw.infra.users.groups import RESOURCE_PLUGIN

    raw_plugins = agent_cfg.get("plugins")
    plugins_cfg = raw_plugins if isinstance(raw_plugins, dict) else {}
    access = _plugin_group_access(server)
    is_admin = bool(getattr(user, "is_admin", False) or getattr(user, "role", "") == "admin")
    items: list[AgentPluginItem] = []
    for plugin in _plugin_manager(server).list_installed():
        if plugin.get("error"):
            continue
        plugin_id = str(plugin["id"])
        if not access.allows(
            user_id=int(user.id),
            is_admin=is_admin,
            resource_type=RESOURCE_PLUGIN,
            resource_key=plugin_id,
            is_owner=False,
        ):
            continue
        global_enabled = plugin.get("enabled", True) is not False
        per_agent_enabled = agent_plugin_enabled(plugins_cfg, plugin_id)
        items.append(
            AgentPluginItem(
                id=plugin_id,
                version=plugin.get("version"),
                name=plugin.get("name"),
                kind=plugin.get("kind"),
                description=plugin.get("description"),
                icon=plugin.get("icon"),
                group=plugin.get("group"),
                loaded=bool(plugin.get("loaded")),
                global_enabled=global_enabled,
                agent_enabled=per_agent_enabled,
                enabled=global_enabled and per_agent_enabled,
                tools=[PluginToolMeta.model_validate(tool) for tool in plugin.get("tools") or []],
            )
        )

    # DSH bundles live in their own ledger. They share the same per-agent
    # ``plugins`` map (``dsh:<native>``) so the switch list is one list.
    from happyclaw.infra.dsh.compat.switch import compat_enabled  # noqa: PLC0415

    dsh_runtime_on = compat_enabled()
    for row in _dsh_rows(server):
        plugin_id = str(row.get("plugin_id") or "")
        if not plugin_id:
            continue
        runtime_raw = row.get("runtime")
        runtime: dict[str, Any] = runtime_raw if isinstance(runtime_raw, dict) else {}
        agent_enabled = agent_plugin_enabled(plugins_cfg, plugin_id)
        state = str(runtime.get("status") or "unknown")
        items.append(
            AgentPluginItem(
                id=plugin_id,
                version=row.get("version"),
                name=row.get("name"),
                kind="dsh",
                description=row.get("description") or "",
                icon=row.get("icon"),
                group="dsh",
                loaded=state in ("ready", "loaded", "installed"),
                global_enabled=dsh_runtime_on,
                agent_enabled=agent_enabled,
                enabled=dsh_runtime_on and agent_enabled,
                source="dsh",
                state=state,
                reason_code=runtime.get("error_code") or row.get("error"),
            )
        )
    return AgentPluginsResponse(plugins=items)


@router.get(
    "/agents/{agent_id}",
    summary="List installed plugins for an agent",
    response_model=AgentPluginsResponse,
)
async def list_agent_plugins(
    agent_id: str,
    server: HappyClawServer = Depends(get_server),
    user: Any = Depends(current_user),
) -> AgentPluginsResponse:
    """List global and per-agent plugin state. Missing agent switches default on."""
    _, cfg = _agent_row_and_config(server, agent_id, user)
    return _agent_plugins_response(server, cfg, user=user)


@router.patch(
    "/agents/{agent_id}",
    summary="Update agent plugin enablement",
    response_model=AgentPluginsResponse,
)
async def patch_agent_plugins(
    agent_id: str,
    body: AgentPluginsPatch,
    server: HappyClawServer = Depends(get_server),
    user: Any = Depends(require_permission("agent_plugins")),
) -> AgentPluginsResponse:
    """Merge plugin switches, preserve tool settings, and reload only this agent."""
    _, cfg = _agent_row_and_config(server, agent_id, user)
    installed = {
        str(item["id"])
        for item in _plugin_manager(server).list_installed()
        if not item.get("error")
    }
    installed_dsh = {
        str(row.get("plugin_id"))
        for row in _dsh_rows(server)
        if row.get("plugin_id")
    }
    unknown = sorted(set(body.plugins) - installed - installed_dsh)
    if unknown:
        raise HappyClawError(ErrorCode.NOT_FOUND, f"plugin {unknown[0]!r} not found")

    runtime = server.app_runtime
    assert runtime is not None
    registry = runtime.agent_registry
    merged = merge_plugins_enabled_settings(
        cfg.get("plugins"),
        {plugin_id: patch.enabled for plugin_id, patch in body.plugins.items()},
    )
    await registry.persist_plugin_tools_config(agent_id, merged)
    await registry.reload(agent_id)
    return _agent_plugins_response(server, registry.get_config(agent_id), user=user)


@router.get("/agents/{agent_id}/tools", summary="List plugin tools for an agent")
async def list_agent_plugin_tools(
    agent_id: str,
    server: HappyClawServer = Depends(get_server),
    user: Any = Depends(current_user),
) -> dict[str, Any]:
    assert server.app_runtime is not None
    row = server.app_runtime.agent_registry.get_row(agent_id)
    if row is None:
        raise HappyClawError(ErrorCode.AGENT_NOT_FOUND, f"agent {agent_id!r} not found")
    _assert_agent_owner(row, user)
    mgr = _plugin_manager(server)
    agent_cfg = server.app_runtime.agent_registry.get_config(agent_id)
    raw_plugins = agent_cfg.get("plugins")
    plugins_cfg: dict[str, Any] = raw_plugins if isinstance(raw_plugins, dict) else {}
    tools_out: list[dict[str, Any]] = []
    for plugin in mgr.list_installed():
        if plugin.get("error"):
            continue
        plugin_id = str(plugin["id"])
        for tool in plugin.get("tools") or []:
            name = str(tool["name"])
            tool_cfg: dict[str, Any] = {}
            plugin_entry = plugins_cfg.get(plugin_id)
            if isinstance(plugin_entry, dict):
                tools_map = plugin_entry.get("tools")
                if isinstance(tools_map, dict):
                    raw_tool = tools_map.get(name)
                    if isinstance(raw_tool, dict):
                        tool_cfg = raw_tool
            # Default on when the agent has no explicit override (matches
            # happyclaw_harness.plugins.tools._tool_enabled).
            if tool_cfg and "enabled" in tool_cfg:
                tool_enabled = bool(tool_cfg.get("enabled"))
            else:
                tool_enabled = True
            tools_out.append(
                {
                    "plugin_id": plugin_id,
                    "name": name,
                    "description": tool.get("description"),
                    "config_fields": tool.get("config_fields") or [],
                    "enabled": tool_enabled,
                    "config": tool_cfg.get("config")
                    if isinstance(tool_cfg.get("config"), dict)
                    else {},
                },
            )
    return {"tools": tools_out}


@router.patch("/agents/{agent_id}/tools", summary="Update agent plugin tool settings")
async def patch_agent_plugin_tools(
    agent_id: str,
    body: AgentPluginToolsPatch,
    server: HappyClawServer = Depends(get_server),
    user: Any = Depends(require_permission("tools")),
) -> dict[str, str]:
    """Persist per-agent plugin tool enable flags and hot-sync the denylist.

    Same storage as Experts → Tools (``config.plugins``). Prefer this over a
    full agent reload so disable takes effect on the next model turn.
    """
    assert server.app_runtime is not None
    row = server.app_runtime.agent_registry.get_row(agent_id)
    if row is None:
        raise HappyClawError(ErrorCode.AGENT_NOT_FOUND, f"agent {agent_id!r} not found")
    _assert_agent_owner(row, user)
    registry = server.app_runtime.agent_registry
    cfg = registry.get_config(agent_id)
    merged = merge_plugins_tool_settings(cfg.get("plugins"), body.plugins)
    await registry.persist_plugin_tools_config(agent_id, merged)
    return {"status": "ok"}
