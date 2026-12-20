from __future__ import annotations

import time
from typing import Any

from fastapi import APIRouter, Depends

from happyclaw.api.common.agent import require_agent_row
from happyclaw.api.deps import current_user, get_server
from happyclaw.api.routers.bao.common import project_identity
from happyclaw.api.routers.bao.models import BaoDispatchBody
from happyclaw.api.routers.bao.snapshot import _agent_workspace, _reject_team_member
from happyclaw.infra.errors import ErrorCode, HappyClawError
from happyclaw.infra.gateway.threads import ThreadRegistry, thread_visible_to
from happyclaw.infra.utils.host_dirs import host_path_text

router = APIRouter()


async def _dispatch_core(
    server: Any,
    user: Any,
    *,
    agent_id: str,
    thread_id: str | None,
    text: str,
    route_reason: dict[str, Any] | None = None,
    source: str = "bao",
    run_id: str | None = None,
) -> dict[str, Any]:
    """Shared dispatch path for ``/dispatch`` and ``/chat``.

    Persists the task before enqueue so the worker always finds a running row.
    Rejects busy / approval-paused threads and team members up front instead of
    reporting success or deferring to a later 409.
    """
    assert server.app_runtime is not None  # noqa: S101
    # ``chat.turn`` pulls in langchain/deepagents; dispatch is a rare endpoint,
    # so pay that import only when a task is actually dispatched.
    from happyclaw.api.routers.chat.models import ChatTurnBody  # noqa: PLC0415
    from happyclaw.api.routers.chat.turn import (  # noqa: PLC0415
        build_dashboard_inbound,
        prepare_dashboard_turn,
        turn_has_content,
    )

    text = text.strip()
    if not text:
        raise HappyClawError(ErrorCode.SLASH_BAD_ARGS, "task text is empty")

    row = require_agent_row(agent_id, user=user, as_user=None, server=server)
    _reject_team_member(server, user, agent_id)
    gateway = server.app_runtime.gateway
    thread_registry = gateway.thread_registry
    created = thread_id is None
    if created:
        # Same dashboard thread factory the "new conversation" button uses;
        # ``rebind=False`` keeps the agent's current chat unchanged.
        thread_id = thread_registry.create_thread(
            agent_id=agent_id,
            user_id=user.id,
            channel_type=ThreadRegistry.CHANNEL_DASHBOARD,
            session_key=ThreadRegistry.dashboard_key(agent_id=agent_id, user_id=user.id),
        )
        thread = thread_registry.get_thread(thread_id)
        if thread is None:
            raise HappyClawError(ErrorCode.NOT_FOUND, "conversation not found")
    else:
        thread_id = thread_id or ""
        thread = thread_registry.get_thread(thread_id)
        if thread is None or thread.agent_id != agent_id:
            raise HappyClawError(ErrorCode.NOT_FOUND, "conversation not found")
        # Defense in depth: prepare_dashboard_turn re-checks visibility, but the
        # busy/approval probes below run before that and must not leak state of
        # conversations this user cannot see.
        if not thread_visible_to(thread, user.id):
            raise HappyClawError(ErrorCode.FORBIDDEN, "conversation not owned by user")

    hub = gateway.ws_hub
    if hub.is_turn_active(thread_id):
        raise HappyClawError(ErrorCode.THREAD_TURN_ACTIVE, "conversation is still replying")
    hitl_store = gateway.processor.hitl_coordinator.store
    pending = hitl_store.pending_thread_ids(
        agent_id=agent_id,
        user_id=user.id,
        any_user=bool(thread.contributed),
    )
    if thread_id in pending:
        raise HappyClawError(ErrorCode.THREAD_TURN_ACTIVE, "conversation is waiting for approval")

    turn = ChatTurnBody(
        text=text,
        messages=[{"role": "user", "content": text}],
        thread_id=thread_id,
        session_key=thread.session_key,
        conversation_mode=thread.conversation_mode or "craft",
    )
    if not turn_has_content(turn):
        raise HappyClawError(ErrorCode.SLASH_BAD_ARGS, "task text is empty")
    prepared = await prepare_dashboard_turn(
        server,
        agent_id=agent_id,
        user=user,
        turn=turn,
    )
    channel_manager = gateway.channel_manager
    if channel_manager is None:
        raise HappyClawError(ErrorCode.AGENT_NOT_RUNNING, "gateway is not ready")
    inbound = build_dashboard_inbound(
        agent_id=agent_id,
        user_id=user.id,
        prepared=prepared,
        turn=turn,
        # No socket belongs to this dispatch; results are written back by the
        # WS turn-completion hook. The synthetic id keeps HITL frames attributable.
        ws_connection_id=f"bao-dispatch:{thread_id}",
        user_is_admin=bool(getattr(user, "is_admin", False)),
    )
    default_root = host_path_text(server.paths.agents_dir)
    key, name, _is_default = project_identity(_agent_workspace(server, row), default_root)
    dispatched_at = int(time.time())
    session_title = thread.title if isinstance(thread.title, str) else ""
    task_repo = server.services.bao_task_repo
    # Persist before enqueue: a very fast worker must still find a running row
    # to write its result into.
    task = task_repo.create(
        user_id=user.id,
        agent_id=agent_id,
        agent_name=row.name,
        thread_id=prepared.thread_id,
        session_title=session_title,
        project_key=key,
        project_name=name,
        task_text=text,
        source=source,
        route_reason=route_reason,
        dispatched_at=dispatched_at,
        run_id=run_id,
    )
    # ``ws_channel`` reaches into the harness/deepagents stack for a single
    # constant; import it only when a task is actually queued.
    from happyclaw.infra.gateway.ws.ws_channel import WS_CHANNEL_ID  # noqa: PLC0415

    try:
        channel_manager.enqueue(WS_CHANNEL_ID, inbound)
    except Exception:
        task_repo.complete_running(
            thread_id=prepared.thread_id,
            agent_id=agent_id,
            status="failed",
            error_text="dispatch enqueue failed",
        )
        if run_id:
            server.services.run_repo.update_status(
                run_id, "failed", error_text="dispatch enqueue failed"
            )
        raise
    return {
        "dispatched": True,
        "created": created,
        "agent_id": agent_id,
        "agent_name": row.name,
        "thread_id": prepared.thread_id,
        "session_title": session_title or None,
        "project_key": key,
        "project_name": name,
        "dispatched_at": dispatched_at,
        "task_id": task.id,
        "task": task.to_dict(),
    }


@router.post("/dispatch", summary="Dispatch a task into a conversation")
async def dispatch_task(
    body: BaoDispatchBody,
    user: Any = Depends(current_user),
    server: Any = Depends(get_server),
) -> dict[str, Any]:
    """Submit a task to an existing thread through the normal chat pipeline.

    This deliberately refuses busy / approval-paused threads and team members
    instead of reporting success: Bao must not imply a task was queued when the
    running turn would swallow it.
    """
    return await _dispatch_core(
        server,
        user,
        agent_id=body.agent_id,
        thread_id=body.thread_id,
        text=body.text,
        route_reason=body.route_reason,
        source=body.source,
        run_id=body.run_id,
    )
