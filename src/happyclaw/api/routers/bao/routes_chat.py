from __future__ import annotations

import time
from typing import Any

from fastapi import APIRouter, Depends, Query

from happyclaw.api.deps import current_user, get_server
from happyclaw.api.routers.bao.common import _match_any, _reply
from happyclaw.api.routers.bao.constants import (
    _ALSO_MARKERS,
    _CANCEL_MARKERS,
    _OVERVIEW_MARKERS,
    _RETRY_MARKERS,
    _STATUS_MARKERS,
    _TARGET_PREFIXES,
    _WAIT_MARKERS,
    CHAT_CONTEXT_MESSAGES,
    DEFAULT_SESSION_LIMIT,
)
from happyclaw.api.routers.bao.models import BaoChatBody, BaoRouteBody, BaoSettingsBody
from happyclaw.api.routers.bao.routes_dispatch import _dispatch_core
from happyclaw.api.routers.bao.routes_routing import route_task
from happyclaw.api.routers.bao.snapshot import (
    _agent_from_text,
    _bao_settings,
    _chat_tasks,
    _overview_payload,
    _pending_clarify,
    _project_ref,
    _referenced_task,
    _set_bao_settings,
    _task_summary,
)
from happyclaw.infra.errors import ErrorCode, HappyClawError

router = APIRouter()


@router.get("/chat", summary="Bao conversation history")
async def chat_history(
    limit: int = Query(100, ge=1, le=200),
    user: Any = Depends(current_user),
    server: Any = Depends(get_server),
) -> dict[str, Any]:
    rows = server.services.bao_message_repo.list_for_user(user.id, limit=limit)
    return {
        "updated_at": int(time.time()),
        "messages": [row.to_dict() for row in rows],
        "settings": _bao_settings(server, user),
    }


@router.get("/settings", summary="Bao notification settings")
async def get_settings(
    user: Any = Depends(current_user),
    server: Any = Depends(get_server),
) -> dict[str, Any]:
    return _bao_settings(server, user)


@router.patch("/settings", summary="Update Bao notification settings")
async def patch_settings(
    body: BaoSettingsBody,
    user: Any = Depends(current_user),
    server: Any = Depends(get_server),
) -> dict[str, Any]:
    colour_fields = {
        field: getattr(body, field)
        for field in ("body_color", "eye_color")
        if field in body.model_fields_set
    }
    return _set_bao_settings(
        server,
        user,
        muted=body.proactive_muted,
        name=body.name,
        identity_set=body.identity_set,
        onboarding_done=body.onboarding_done,
        shape=body.shape,
        color=body.color,
        follow_theme=body.follow_theme,
        **colour_fields,
    )


@router.post("/chat", summary="Talk to Bao")
async def chat(
    body: BaoChatBody,
    user: Any = Depends(current_user),
    server: Any = Depends(get_server),
) -> dict[str, Any]:
    """One conversational turn: remember, resolve references, maybe dispatch.

    Deterministic phrase matching decides the intent. Bao only reads its own
    task/message ledgers and calls the existing route/dispatch path — it never
    touches a workspace or runs a command on the user's behalf.
    """
    assert server.app_runtime is not None  # noqa: S101
    text = body.text.strip()
    if not text:
        raise HappyClawError(ErrorCode.SLASH_BAD_ARGS, "message text is empty")

    msg_repo = server.services.bao_message_repo
    task_repo = server.services.bao_task_repo
    history = msg_repo.list_for_user(user.id, limit=CHAT_CONTEXT_MESSAGES)
    text_cf = text.casefold()
    referenced = _referenced_task(server, user, history)
    pending = _pending_clarify(history)

    if _match_any(text_cf, _CANCEL_MARKERS):
        intent = "cancel"
    elif _match_any(text_cf, _WAIT_MARKERS):
        intent = "wait"
    elif _match_any(text_cf, _STATUS_MARKERS):
        intent = "status"
    elif _match_any(text_cf, _ALSO_MARKERS):
        intent = "also"
    elif _match_any(text_cf, _RETRY_MARKERS):
        intent = "retry"
    elif _match_any(text_cf, _OVERVIEW_MARKERS):
        intent = "overview"
    elif pending is not None and (
        _match_any(text_cf, _TARGET_PREFIXES) or _agent_from_text(server, user, text_cf)
    ):
        intent = "target"
    else:
        intent = "new_task"

    user_msg = msg_repo.append(
        user_id=user.id,
        role="user",
        text=text,
        intent=intent,
        refs={"task_id": referenced["id"]} if referenced else None,
    )

    reply: dict[str, Any]
    extra: dict[str, Any] = {}
    task_payload: dict[str, Any] | None = None

    if intent == "cancel":
        if referenced is not None:
            task_repo.acknowledge(user.id, [referenced["id"]])
        reply = _reply("cancel")
    elif intent == "wait":
        reply = _reply("wait")
    elif intent == "status":
        rows = _chat_tasks(server, user, limit=3)
        extra["tasks"] = rows
        if not rows:
            reply = _reply("status_empty")
        else:
            summary = _task_summary(rows)
            reply = _reply("status", {"summary": summary, "count": len(rows)})
    elif intent == "overview":
        overview = _overview_payload(server, user, DEFAULT_SESSION_LIMIT)
        projects = overview["projects"]
        names = "、".join(str(project["name"] or "默认项目") for project in projects[:6])
        reply = _reply(
            "overview",
            {
                "count": len(projects),
                "agents": overview["totals"]["agents"],
                "names": names,
            },
        )
        extra["projects"] = [_project_ref(project) for project in projects]
    elif intent in ("also", "retry"):
        if referenced is None:
            reply = _reply("no_task")
        else:
            try:
                dispatched = await _dispatch_core(
                    server,
                    user,
                    agent_id=str(referenced["agent_id"]),
                    thread_id=str(referenced["thread_id"]),
                    text=str(referenced["task_text"]),
                    route_reason={"code": intent, "params": {"task_id": referenced["id"]}},
                    source=f"bao-chat-{intent}",
                )
                task_payload = dispatched["task"]
                extra["dispatch"] = dispatched
                reply = _reply("dispatch", {"agent": dispatched["agent_name"]})
            except HappyClawError as exc:
                reply = _chat_dispatch_error(exc)
    elif intent == "target":
        target = _agent_from_text(server, user, text_cf)
        pending_text = str((pending or {}).get("pending_text") or "").strip()
        if target is None or not pending_text:
            reply = _reply("clarify", {"text": pending_text})
        else:
            reply, task_payload, extra = await _chat_dispatch(
                server,
                user,
                agent_id=target[0],
                thread_id=None,
                text=pending_text,
                source="bao-chat-target",
            )
    else:
        agent_id = (body.agent_id or "").strip()
        if agent_id:
            reply, task_payload, extra = await _chat_dispatch(
                server,
                user,
                agent_id=agent_id,
                thread_id=(body.thread_id or "").strip() or None,
                text=text,
                source="bao-chat-manual",
            )
        else:
            decision = await route_task(
                BaoRouteBody(text=text, scope=body.scope, project_key=body.project_key),
                user=user,
                server=server,
            )
            extra["decision"] = decision
            if decision.get("decided"):
                agent = decision["agent"]
                thread = decision.get("thread")
                reply, task_payload, dispatched = await _chat_dispatch(
                    server,
                    user,
                    agent_id=str(agent["agent_id"]),
                    thread_id=str(thread["thread_id"]) if thread else None,
                    text=text,
                    route_reason=decision.get("reason"),
                    source="bao-chat",
                )
                extra.update(dispatched)
            else:
                reason = decision.get("reason") or {}
                code = str(reason.get("code") or "")
                params = dict(reason.get("params") or {})
                if code == "team_member":
                    reply = _reply(
                        "team_member",
                        {"agent": params.get("agent", ""), "team": params.get("team", "")},
                    )
                else:
                    reply = _reply("clarify", {"text": text})
                extra["needs_target"] = True
                extra["candidates"] = decision.get("candidates")

    refs: dict[str, Any] = {}
    if task_payload is not None:
        refs.update(
            {
                "task_id": task_payload["id"],
                "agent_id": task_payload["agent_id"],
                "thread_id": task_payload["thread_id"],
            }
        )
    if intent == "clarify" or extra.get("needs_target"):
        refs["pending_text"] = text
        if extra.get("candidates"):
            refs["candidates"] = extra["candidates"]
    bao_msg = msg_repo.append(
        user_id=user.id,
        role="bao",
        text=str(reply["reply_text"]),
        intent=str(reply["reply_code"]),
        refs=refs or None,
        task_id=task_payload["id"] if task_payload else None,
    )
    return {
        "intent": intent,
        "messages": [user_msg.to_dict(), bao_msg.to_dict()],
        "task": task_payload,
        "settings": _bao_settings(server, user),
        **reply,
        **extra,
    }


def _chat_dispatch_error(exc: HappyClawError) -> dict[str, Any]:
    if exc.code == ErrorCode.TEAM_MEMBER_NOT_DIRECT:
        return _reply(
            "team_member",
            {
                "agent": str(exc.details.get("agent_id") or ""),
                "team": str(exc.details.get("team_name") or ""),
            },
        )
    if exc.code == ErrorCode.THREAD_TURN_ACTIVE:
        return _reply("busy")
    raise exc


async def _chat_dispatch(
    server: Any,
    user: Any,
    *,
    agent_id: str,
    thread_id: str | None,
    text: str,
    route_reason: dict[str, Any] | None = None,
    source: str,
) -> tuple[dict[str, Any], dict[str, Any] | None, dict[str, Any]]:
    try:
        dispatched = await _dispatch_core(
            server,
            user,
            agent_id=agent_id,
            thread_id=thread_id,
            text=text,
            route_reason=route_reason,
            source=source,
        )
    except HappyClawError as exc:
        return _chat_dispatch_error(exc), None, {}
    return (
        _reply("dispatch", {"agent": dispatched["agent_name"]}),
        dispatched["task"],
        {"dispatch": dispatched},
    )
