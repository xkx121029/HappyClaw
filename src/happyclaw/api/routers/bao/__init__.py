"""Bao companion API: cross-project status and task dispatch.

Bao is the dashboard's always-on companion. Everything returned here is read
from the same registries the chat page uses (agent registry, thread registry,
WebSocket hub, HITL store), so the panel never shows optimistic placeholder
state. Dispatch reuses the chat turn preparation path and the existing WS
channel queue instead of introducing a second execution route.
"""

from __future__ import annotations

from fastapi import APIRouter

# Names that the pre-split ``bao`` module exposed at top level; kept importable
# for callers that reference them through the package.
from happyclaw.api.common.agent import require_agent_row
from happyclaw.api.routers.bao.common import (
    _hex_or_none,
    _json_object,
    _look_id,
    _match_any,
    _norm_path,
    _parse_model_json,
    _reply,
    _text_matches,
    project_identity,
)
from happyclaw.api.routers.bao.constants import (
    BAO_LOOK_MAX,
    BAO_NAME_MAX,
    BAO_PREFS_KEY,
    CHAT_CONTEXT_MESSAGES,
    CHAT_HISTORY_LIMIT,
    DEFAULT_BAO_COLOR,
    DEFAULT_BAO_NAME,
    DEFAULT_BAO_SHAPE,
    DEFAULT_PROJECT_KEY,
    DEFAULT_SESSION_LIMIT,
    MAX_SESSION_LIMIT,
)
from happyclaw.api.routers.bao.models import (
    BaoChatBody,
    BaoDispatchBody,
    BaoRouteBody,
    BaoSettingsBody,
    BaoTaskImportBody,
    TaskAckBody,
)
from happyclaw.api.routers.bao.routes_chat import (
    _chat_dispatch,
    _chat_dispatch_error,
    chat,
    chat_history,
    get_settings,
    patch_settings,
)
from happyclaw.api.routers.bao.routes_chat import router as chat_router
from happyclaw.api.routers.bao.routes_dispatch import _dispatch_core, dispatch_task
from happyclaw.api.routers.bao.routes_dispatch import router as dispatch_router
from happyclaw.api.routers.bao.routes_overview import get_overview
from happyclaw.api.routers.bao.routes_overview import router as overview_router
from happyclaw.api.routers.bao.routes_plan import (
    acknowledge_runs,
    create_run,
    create_team_from_plan,
    get_run,
    list_runs,
    plan_task,
)
from happyclaw.api.routers.bao.routes_plan import router as plan_router
from happyclaw.api.routers.bao.routes_routing import _model_route, logger, route_task
from happyclaw.api.routers.bao.routes_routing import router as routing_router
from happyclaw.api.routers.bao.routes_tasks import (
    acknowledge_tasks,
    import_router,
    import_tasks,
    list_tasks,
)
from happyclaw.api.routers.bao.routes_tasks import router as tasks_router
from happyclaw.api.routers.bao.snapshot import (
    _agent_from_text,
    _agent_ref,
    _agent_workspace,
    _bao_section,
    _bao_settings,
    _candidates_payload,
    _chat_tasks,
    _decision,
    _needs_target,
    _overview_payload,
    _pending_clarify,
    _pick_router_agent,
    _project_of_session,
    _project_ref,
    _referenced_task,
    _reject_team_member,
    _session_ref,
    _set_bao_settings,
    _task_summary,
    _team_hosts,
    _team_member_info,
    _visible_agent_rows,
)
from happyclaw.infra.errors import ErrorCode, HappyClawError
from happyclaw.infra.gateway.threads import (
    ThreadRegistry,
    thread_row_has_messages,
    thread_visible_to,
)
from happyclaw.infra.utils.host_dirs import host_path_text

router = APIRouter()
router.include_router(overview_router)
router.include_router(routing_router)
router.include_router(tasks_router)
router.include_router(chat_router)
router.include_router(import_router)
router.include_router(dispatch_router)
router.include_router(plan_router)

__all__ = [
    "BAO_LOOK_MAX",
    "BAO_NAME_MAX",
    "BAO_PREFS_KEY",
    "CHAT_CONTEXT_MESSAGES",
    "CHAT_HISTORY_LIMIT",
    "DEFAULT_BAO_COLOR",
    "DEFAULT_BAO_NAME",
    "DEFAULT_BAO_SHAPE",
    "DEFAULT_PROJECT_KEY",
    "DEFAULT_SESSION_LIMIT",
    "MAX_SESSION_LIMIT",
    "BaoChatBody",
    "BaoDispatchBody",
    "BaoRouteBody",
    "BaoSettingsBody",
    "BaoTaskImportBody",
    "ErrorCode",
    "HappyClawError",
    "TaskAckBody",
    "ThreadRegistry",
    "_agent_from_text",
    "_agent_ref",
    "_agent_workspace",
    "_bao_section",
    "_bao_settings",
    "_candidates_payload",
    "_chat_dispatch",
    "_chat_dispatch_error",
    "_chat_tasks",
    "_decision",
    "_dispatch_core",
    "_hex_or_none",
    "_json_object",
    "_look_id",
    "_match_any",
    "_model_route",
    "_needs_target",
    "_norm_path",
    "_overview_payload",
    "_parse_model_json",
    "_pending_clarify",
    "_pick_router_agent",
    "_project_of_session",
    "_project_ref",
    "_referenced_task",
    "_reject_team_member",
    "_reply",
    "_session_ref",
    "_set_bao_settings",
    "_task_summary",
    "_team_hosts",
    "_team_member_info",
    "_text_matches",
    "_visible_agent_rows",
    "acknowledge_runs",
    "acknowledge_tasks",
    "chat",
    "chat_history",
    "create_run",
    "create_team_from_plan",
    "dispatch_task",
    "get_run",
    "list_runs",
    "plan_task",
    "get_overview",
    "get_settings",
    "host_path_text",
    "import_tasks",
    "list_tasks",
    "logger",
    "patch_settings",
    "project_identity",
    "require_agent_row",
    "route_task",
    "router",
    "thread_row_has_messages",
    "thread_visible_to",
]
