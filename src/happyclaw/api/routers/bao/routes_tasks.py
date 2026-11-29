from __future__ import annotations

import time
from typing import Any

from fastapi import APIRouter, Depends, Query

from happyclaw.api.deps import current_user, get_server
from happyclaw.api.routers.bao.models import BaoTaskImportBody, TaskAckBody

router = APIRouter()
import_router = APIRouter()


@router.get("/tasks", summary="Bao dispatch ledger")
async def list_tasks(
    limit: int = Query(50, ge=1, le=200),
    ack: bool = Query(True),
    user: Any = Depends(current_user),
    server: Any = Depends(get_server),
) -> dict[str, Any]:
    """Return persisted dispatch records; optionally acknowledge what the page saw.

    ``ack=false`` is used by the Home inbox, which must keep unread counts until
    the user explicitly acknowledges a task. Running tasks whose turn
    disappeared are first reconciled so a process restart converges to an
    explicit failure instead of a permanent spinner.
    """
    assert server.app_runtime is not None  # noqa: S101
    repo = server.services.bao_task_repo
    hub = server.app_runtime.gateway.ws_hub
    repo.reconcile_interrupted(
        user_id=user.id,
        active_thread_ids=hub.active_thread_ids,
    )
    rows = repo.list_for_user(user.id, limit=limit)
    if ack:
        terminal = [row.id for row in rows if row.status in ("done", "failed")]
        repo.acknowledge(user.id, terminal)
    return {
        "updated_at": int(time.time()),
        "tasks": [row.to_dict() for row in rows],
        "retention": {
            "max_per_user": 200,
            "max_age_days": 30,
        },
    }


@router.post("/tasks/ack", summary="Acknowledge finished Bao tasks")
async def acknowledge_tasks(
    body: TaskAckBody,
    user: Any = Depends(current_user),
    server: Any = Depends(get_server),
) -> dict[str, Any]:
    """Mark explicit reads only — opening the inbox never acknowledges tasks."""
    repo = server.services.bao_task_repo
    acknowledged = repo.acknowledge(user.id, body.ids)
    return {"ok": True, "acknowledged": acknowledged}


@import_router.post("/tasks/import", summary="Import browser-local Bao tasks once")
async def import_tasks(
    body: BaoTaskImportBody,
    user: Any = Depends(current_user),
    server: Any = Depends(get_server),
) -> dict[str, Any]:
    """Idempotently move pre-upgrade localStorage records into ``bao_tasks``."""
    repo = server.services.bao_task_repo
    imported, skipped = repo.import_legacy(user.id, body.tasks)
    return {
        "imported": imported,
        "skipped": skipped,
        "updated_at": int(time.time()),
    }
