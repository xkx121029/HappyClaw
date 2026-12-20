from __future__ import annotations

import json
import time
from typing import Any, cast

from happyclaw.api.routers.bao.common import (
    _hex_or_none,
    _json_object,
    _look_id,
    project_identity,
)
from happyclaw.api.routers.bao.constants import (
    _BAO_HEX_RE,
    _BAO_LOOK_RE,
    _BUSY_STATES,
    _UNSET,
    BAO_NAME_MAX,
    BAO_PREFS_KEY,
    DEFAULT_BAO_COLOR,
    DEFAULT_BAO_NAME,
    DEFAULT_BAO_SHAPE,
)
from happyclaw.infra.agents.capabilities import capabilities_for_row, capability_summary
from happyclaw.infra.agents.workspace.dir import workspace_dir_from_config_json
from happyclaw.infra.errors import ErrorCode, HappyClawError
from happyclaw.infra.gateway.threads import thread_row_has_messages
from happyclaw.infra.utils.host_dirs import host_path_text


def _bao_section(server: Any, user: Any) -> dict[str, Any]:
    row = server.services.user_repo.get(user.id)
    data = _json_object(getattr(row, "preferences_json", None) if row is not None else None)
    section = data.get(BAO_PREFS_KEY)
    return dict(section) if isinstance(section, dict) else {}


def _bao_settings(server: Any, user: Any) -> dict[str, Any]:
    section = _bao_section(server, user)
    name = section.get("name")
    return {
        "proactive_muted": bool(section.get("proactive_muted")),
        "name": name.strip() if isinstance(name, str) and name.strip() else DEFAULT_BAO_NAME,
        "identity_set": bool(section.get("identity_set")),
        "onboarding_done": bool(section.get("onboarding_done")),
        "shape": _look_id(section.get("shape"), DEFAULT_BAO_SHAPE),
        "color": _look_id(section.get("color"), DEFAULT_BAO_COLOR),
        "body_color": _hex_or_none(section.get("body_color")),
        "eye_color": _hex_or_none(section.get("eye_color")),
        "follow_theme": bool(section.get("follow_theme")),
    }


def _set_bao_settings(
    server: Any,
    user: Any,
    *,
    muted: bool | None = None,
    name: str | None = None,
    identity_set: bool | None = None,
    onboarding_done: bool | None = None,
    shape: str | None = None,
    color: str | None = None,
    body_color: Any = _UNSET,
    eye_color: Any = _UNSET,
    follow_theme: bool | None = None,
) -> dict[str, Any]:
    row = server.services.user_repo.get(user.id)
    data = _json_object(getattr(row, "preferences_json", None) if row is not None else None)
    section = data.get(BAO_PREFS_KEY)
    merged = dict(section) if isinstance(section, dict) else {}
    if muted is not None:
        merged["proactive_muted"] = bool(muted)
    if name is not None:
        cleaned = " ".join(name.split())
        if not cleaned:
            raise HappyClawError(ErrorCode.SLASH_BAD_ARGS, "assistant name must not be blank")
        if len(cleaned) > BAO_NAME_MAX:
            raise HappyClawError(
                ErrorCode.SLASH_BAD_ARGS,
                f"assistant name must be at most {BAO_NAME_MAX} characters",
            )
        merged["name"] = cleaned
        merged["identity_set"] = True
    if identity_set is not None:
        merged["identity_set"] = bool(identity_set)
    if onboarding_done is not None:
        merged["onboarding_done"] = bool(onboarding_done)
    for field, value in (("shape", shape), ("color", color)):
        if value is None:
            continue
        cleaned = value.strip()
        if not _BAO_LOOK_RE.match(cleaned):
            raise HappyClawError(
                ErrorCode.SLASH_BAD_ARGS,
                f"assistant {field} must be a mascot engine id",
            )
        merged[field] = cleaned
    for field, value in (("body_color", body_color), ("eye_color", eye_color)):
        if value is _UNSET:
            continue
        if value is None:
            merged.pop(field, None)
            continue
        if not isinstance(value, str) or not _BAO_HEX_RE.match(value.strip()):
            raise HappyClawError(
                ErrorCode.SLASH_BAD_ARGS,
                f"assistant {field} must be a #rrggbb colour",
            )
        merged[field] = value.strip().lower()
    if follow_theme is not None:
        merged["follow_theme"] = bool(follow_theme)
    data[BAO_PREFS_KEY] = merged
    server.services.user_repo.set_preferences_json(user.id, json.dumps(data, ensure_ascii=False))
    return _bao_settings(server, user)


def _chat_tasks(server: Any, user: Any, limit: int = 3) -> list[dict[str, Any]]:
    rows = server.services.bao_task_repo.list_for_user(user.id, limit=limit)
    return [row.to_dict() for row in rows]


def _task_summary(tasks: list[dict[str, Any]]) -> str:
    parts: list[str] = []
    for task in tasks:
        label = {
            "running": "进行中",
            "awaiting": "等你审批",
            "done": "已完成",
            "failed": "失败",
        }.get(str(task.get("status")), str(task.get("status")))
        detail = str(task.get("result_text") or task.get("error_text") or "").strip()
        detail = detail[:80]
        parts.append(
            f"{task.get('agent_name') or task.get('agent_id')}「{task.get('task_text')}」{label}"
            + (f"：{detail}" if detail else "")
        )
    return "；".join(parts)


def _referenced_task(server: Any, user: Any, history: list[Any]) -> dict[str, Any] | None:
    """Resolve "刚才那个" using message refs first, then the ledger."""
    repo = server.services.bao_task_repo
    for message in reversed(history):
        refs = message.refs() if hasattr(message, "refs") else {}
        task_id = refs.get("task_id") or getattr(message, "task_id", None)
        if task_id:
            row = repo.get(str(task_id))
            if row is not None:
                # ``to_dict()`` 在仓储侧是鸭子类型 Any，返回契约要求显式收窄。
                return cast("dict[str, Any]", row.to_dict())
    rows = repo.list_for_user(user.id, limit=1)
    return cast("dict[str, Any]", rows[0].to_dict()) if rows else None


def _pending_clarify(history: list[Any]) -> dict[str, Any] | None:
    for message in reversed(history):
        if getattr(message, "intent", "") != "clarify":
            continue
        refs = message.refs() if hasattr(message, "refs") else {}
        if isinstance(refs.get("pending_text"), str) and refs["pending_text"].strip():
            return refs
    return None


def _agent_from_text(server: Any, user: Any, text_cf: str) -> tuple[str, str] | None:
    """Deterministic ``(agent_id, agent_name)`` lookup from a target reply."""
    for row in _visible_agent_rows(server, user):
        name = str(row.name or "").strip()
        if name and name.casefold() in text_cf:
            return row.agent_id, name
    return None


def _visible_agent_rows(server: Any, user: Any) -> list[Any]:
    registry = server.app_runtime.agent_registry
    owned = registry.list_agents(user.id)
    shared = server.services.agent_repo.list_shared(
        exclude_user_id=user.id,
        viewer_user_id=None if user.is_admin else user.id,
    )
    return list({row.agent_id: row for row in [*shared, *owned]}.values())


def _agent_workspace(server: Any, row: Any) -> str:
    try:
        path = workspace_dir_from_config_json(
            row.config_json,
            paths=server.paths,
            agent_id=row.agent_id,
            ensure=False,
        )
    except Exception:  # noqa: BLE001 - a broken config must not blank the panel
        return ""
    return host_path_text(path)


def _team_hosts(
    server: Any, rows: list[Any] | None = None, user: Any | None = None
) -> dict[str, dict[str, str]]:
    """Map ``member_agent_id -> {team_agent_id, team_name}``.

    Team members have no independently started runtime, so dispatching to them
    ends in ``409 AGENT_NOT_RUNNING``. The router must know that up front and
    send work to the team (or the member's project conversation) instead.
    """
    registry = getattr(server.app_runtime, "agent_registry", None)
    teams = getattr(registry, "teams", None)
    if teams is None or not hasattr(teams, "visible_member_ids"):
        return {}
    # ``agents.teams.service`` drags in the whole harness/deepagents stack; the
    # panel only needs it when team rows actually exist, so import it here.
    from happyclaw.infra.agents.teams.service import is_team_agent  # noqa: PLC0415

    candidates = rows if rows is not None else []
    hosts: dict[str, dict[str, str]] = {}
    for row in candidates:
        if not is_team_agent(row):
            continue
        try:
            members = teams.visible_member_ids(row.agent_id)
        except Exception:  # noqa: BLE001 - a broken manifest must not break routing
            continue
        if not isinstance(members, (list, tuple, set, frozenset)):
            continue
        for member_id in members:
            hosts.setdefault(
                str(member_id),
                {
                    "team_agent_id": str(row.agent_id),
                    "team_name": str(row.name or row.agent_id),
                },
            )
    return hosts


def _team_member_info(server: Any, user: Any, agent_id: str) -> dict[str, str] | None:
    try:
        rows = _visible_agent_rows(server, user)
    except Exception:  # noqa: BLE001 - routing must not fail on a registry hiccup
        return None
    return _team_hosts(server, rows).get(agent_id)


def _reject_team_member(server: Any, user: Any, agent_id: str) -> None:
    info = _team_member_info(server, user, agent_id)
    if info is None:
        return
    raise HappyClawError(
        ErrorCode.TEAM_MEMBER_NOT_DIRECT,
        f"{agent_id} is a member of team {info['team_name']}; "
        "dispatch to that team or the project conversation instead",
        details={"agent_id": agent_id, **info},
    )


def _overview_payload(server: Any, user: Any, session_limit: int) -> dict[str, Any]:
    assert server.app_runtime is not None  # noqa: S101
    gateway = server.app_runtime.gateway
    thread_registry = gateway.thread_registry
    hub = gateway.ws_hub
    hitl_store = gateway.processor.hitl_coordinator.store
    message_repo = server.services.thread_message_repo
    default_root = host_path_text(server.paths.agents_dir)

    projects: dict[str, dict[str, Any]] = {}
    visible_rows = _visible_agent_rows(server, user)
    team_hosts = _team_hosts(server, visible_rows)
    for row in visible_rows:
        workspace = _agent_workspace(server, row)
        key, name, is_default = project_identity(workspace, default_root)
        project = projects.get(key)
        if project is None:
            project = projects[key] = {
                "key": key,
                "name": name,
                "is_default": is_default,
                "workspace_dir": workspace,
                "agents": [],
                "sessions": [],
            }
        state = str(row.last_state or "stopped")
        # Most agents leave ``default_model`` empty and rely on the provider's
        # auto-selected model, so a bare ``default_model`` check would mark
        # working agents as model-less. Mirror the registry's own rule.
        registry = server.app_runtime.agent_registry
        harness_manager = getattr(registry, "_harness_manager", None)
        shared_factory = getattr(harness_manager, "shared_factory", None)
        model_ready = bool(shared_factory) or bool((row.default_model or "").strip())
        team_host = team_hosts.get(row.agent_id)
        caps = capabilities_for_row(row)
        agent_entry = {
            "agent_id": row.agent_id,
            "name": row.name,
            "state": state,
            "last_error": row.last_error or None,
            "model_ready": model_ready,
            "direct_dispatchable": team_host is None,
            "direct_dispatch_hint": "team_member" if team_host else None,
            "team_name": team_host["team_name"] if team_host else None,
            "kind": str(getattr(row, "kind", "expert") or "expert"),
            "visibility": str(getattr(row, "visibility", "library") or "library"),
            "capabilities": caps,
            "capability_summary": capability_summary(caps),
        }
        project["agents"].append(agent_entry)

        threads = thread_registry.list_visible_threads(
            agent_id=row.agent_id,
            user_id=user.id,
            limit=session_limit,
        )
        awaiting_ids = hitl_store.pending_thread_ids(agent_id=row.agent_id, user_id=user.id)
        shared_awaiting_ids = hitl_store.pending_thread_ids(
            agent_id=row.agent_id,
            user_id=user.id,
            any_user=True,
        )
        ids_with_messages = message_repo.threads_with_messages([t.thread_id for t in threads])
        for thread in threads:
            # Same "has real content" rule as the chat sidebar: a title alone
            # does not mean a usable conversation.
            has_messages = thread_row_has_messages(thread) and (
                thread.thread_id in ids_with_messages
                or message_repo.projection_status(thread.thread_id) != "ready"
            )
            if not has_messages:
                continue
            project["sessions"].append(
                {
                    "agent_id": row.agent_id,
                    "agent_name": row.name,
                    "thread_id": thread.thread_id,
                    "title": thread.title if isinstance(thread.title, str) else None,
                    "last_active": thread.last_active,
                    "created_at": thread.created_at,
                    "turn_active": hub.is_turn_active(thread.thread_id),
                    "awaiting_user": thread.thread_id
                    in (shared_awaiting_ids if thread.contributed else awaiting_ids),
                    "contributed": bool(thread.contributed),
                }
            )

    payload_projects: list[dict[str, Any]] = []
    for project in projects.values():
        agents = project["agents"]
        sessions = sorted(
            project["sessions"],
            key=lambda item: int(item["last_active"] or 0),
            reverse=True,
        )
        running_agents = sum(1 for agent in agents if agent["state"] in _BUSY_STATES)
        active_turns = sum(1 for session in sessions if session["turn_active"])
        awaiting_user = sum(1 for session in sessions if session["awaiting_user"])
        failed_agents = sum(1 for agent in agents if agent["last_error"])
        payload_projects.append(
            {
                **project,
                "agents": sorted(agents, key=lambda item: str(item["name"] or "").casefold()),
                "sessions": sessions[:session_limit],
                "running_agents": running_agents,
                "active_turns": active_turns,
                "awaiting_user": awaiting_user,
                "failed_agents": failed_agents,
            }
        )

    payload_projects.sort(
        key=lambda project: (
            0 if project["is_default"] else 1,
            -max((int(s["last_active"] or 0) for s in project["sessions"]), default=0),
            str(project["name"] or "").casefold(),
        )
    )
    # Lazy auto-sedimentation: opening Bao is a natural checkpoint to promote
# generated experts that have proven useful. Never let it break the panel.
    try:
        from happyclaw.infra.agents.promotion import scan_promotions  # noqa: PLC0415

        scan_promotions(server.services.db, user_id=user.id)
    except Exception:  # noqa: BLE001
        pass
    run_repo = getattr(server.services, "run_repo", None)
    runs: list[dict[str, Any]] = []
    unread_runs = 0
    if run_repo is not None:
        try:
            raw_runs = run_repo.list_for_user(user.id, limit=20)
            if isinstance(raw_runs, list):
                runs = [row.to_dict() for row in raw_runs]
                unread_runs = int(run_repo.count_unread(user.id))
        except Exception:  # noqa: BLE001 - the panel must render without the ledger
            runs = []
            unread_runs = 0
    return {
        "updated_at": int(time.time()),
        "projects": payload_projects,
        "runs": runs,
        "unread_runs": unread_runs,
        "totals": {
            "projects": len(payload_projects),
            "agents": sum(len(project["agents"]) for project in payload_projects),
            "running_agents": sum(project["running_agents"] for project in payload_projects),
            "active_turns": sum(project["active_turns"] for project in payload_projects),
            "awaiting_user": sum(project["awaiting_user"] for project in payload_projects),
            "failed_agents": sum(project["failed_agents"] for project in payload_projects),
        },
    }


def _project_ref(project: dict[str, Any]) -> dict[str, Any]:
    return {
        "key": project["key"],
        "name": project["name"],
        "is_default": project["is_default"],
    }


def _agent_ref(agent: dict[str, Any]) -> dict[str, Any]:
    return {
        "agent_id": agent["agent_id"],
        "name": agent["name"],
        "state": agent["state"],
        "model_ready": agent["model_ready"],
        "direct_dispatchable": agent.get("direct_dispatchable", True),
        "direct_dispatch_hint": agent.get("direct_dispatch_hint"),
        "team_name": agent.get("team_name"),
        "capabilities": agent.get("capabilities") or {},
        "capability_summary": agent.get("capability_summary") or "",
    }


def _session_ref(session: dict[str, Any]) -> dict[str, Any]:
    return {
        "agent_id": session["agent_id"],
        "agent_name": session["agent_name"],
        "thread_id": session["thread_id"],
        "title": session["title"],
        "last_active": session["last_active"],
        "turn_active": session["turn_active"],
        "awaiting_user": session["awaiting_user"],
    }


def _decision(
    project: dict[str, Any],
    agent: dict[str, Any],
    session: dict[str, Any] | None,
    *,
    code: str,
    params: dict[str, Any],
) -> dict[str, Any]:
    if agent.get("direct_dispatchable") is False:
        # A team member has no independently started runtime. Routing to it would
        # only fail later with 409 AGENT_NOT_RUNNING, so refuse with the reason
        # and the owning team here.
        return {
            "decided": False,
            "needs_target": True,
            "direct_dispatchable": False,
            "blocked": "team_member",
            "project": _project_ref(project),
            "agent": _agent_ref(agent),
            "thread": None,
            "create_thread": False,
            "reason": {
                "code": "team_member",
                "params": {
                    "agent": agent["name"],
                    "team": agent.get("team_name") or "",
                },
            },
        }
    return {
        "decided": True,
        "needs_target": False,
        "project": _project_ref(project),
        "agent": _agent_ref(agent),
        "thread": _session_ref(session) if session else None,
        "create_thread": session is None,
        "reason": {"code": code, "params": params},
    }


def _project_of_session(
    candidates: list[dict[str, Any]], session: dict[str, Any]
) -> tuple[dict[str, Any], dict[str, Any]]:
    for project in candidates:
        for item in project["sessions"]:
            if item["thread_id"] == session["thread_id"]:
                agent = next(
                    (a for a in project["agents"] if a["agent_id"] == session["agent_id"]),
                    None,
                )
                if agent is not None:
                    return project, agent
    raise HappyClawError(ErrorCode.NOT_FOUND, "conversation not found")


def _candidates_payload(projects: list[dict[str, Any]]) -> dict[str, Any]:
    return {
        "projects": [_project_ref(project) for project in projects[:5]],
        "agents": [
            {
                **_agent_ref(agent),
                "project_key": project["key"],
                "project_name": project["name"],
            }
            for project in projects
            for agent in project["agents"]
        ][:8],
        "sessions": [
            _session_ref(session) for project in projects for session in project["sessions"]
        ][:5],
    }


def _needs_target(
    code: str,
    *,
    projects: list[dict[str, Any]],
    attempt: dict[str, Any] | None = None,
) -> dict[str, Any]:
    payload: dict[str, Any] = {
        "decided": False,
        "needs_target": True,
        "reason": {"code": code, "params": {}},
        "candidates": _candidates_payload(projects),
    }
    if attempt is not None:
        payload["model_attempt"] = attempt
    return payload


def _pick_router_agent(server: Any, projects: list[dict[str, Any]]) -> tuple[Any, str] | None:
    pairs = [(project, agent) for project in projects for agent in project["agents"]]
    pairs = [
        pair
        for pair in pairs
        if pair[1].get("model_ready") and pair[1].get("direct_dispatchable", True)
    ]
    if not pairs:
        return None
    pairs.sort(key=lambda pair: 0 if pair[1].get("state") in _BUSY_STATES else 1)
    registry = server.app_runtime.agent_registry
    for _project, agent in pairs:
        try:
            runtime_agent = registry.get_agent(agent["agent_id"])
        except Exception:  # noqa: BLE001 - stopped agents may not be loaded
            continue
        if runtime_agent is not None:
            return runtime_agent, agent["agent_id"]
    return None
