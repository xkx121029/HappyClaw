"""OpenHands coding-agent engine endpoints (backend integration)."""

from __future__ import annotations

from typing import Any

from fastapi import APIRouter, Depends, HTTPException
from pydantic import BaseModel, Field

from happyclaw.api.deps import get_server
from happyclaw.infra.openhands import OpenHandsEngine, OpenHandsError

router = APIRouter()


class OpenHandsRunRequest(BaseModel):
    task: str = Field(..., min_length=1, max_length=8000)
    workspace: str | None = Field(
        default=None,
        description="Absolute workspace path; defaults to the server home directory.",
    )
    model: str | None = None
    api_key: str | None = Field(default=None, exclude=True)
    base_url: str | None = None
    accept_gate: bool = Field(
        default=True,
        description="Append the shared agent_gate.py acceptance contract to the task.",
    )


def _engine() -> OpenHandsEngine:
    return OpenHandsEngine()


@router.get("/status", summary="OpenHands engine status")
async def openhands_status(server: Any = Depends(get_server)) -> dict[str, Any]:
    """Report whether the isolated OpenHands SDK runtime is available."""
    return _engine().status().as_dict()


@router.post("/run", summary="Run an OpenHands coding task")
async def openhands_run(
    body: OpenHandsRunRequest,
    server: Any = Depends(get_server),
) -> dict[str, Any]:
    """Execute a single autonomous coding task through the OpenHands engine."""
    workspace = body.workspace
    if not workspace:
        home = getattr(server, "paths", None)
        workspace = str(home.root) if home is not None else "."
    try:
        result = _engine().run(
            body.task,
            workspace=workspace,
            model=body.model,
            api_key=body.api_key,
            base_url=body.base_url,
            accept_gate=body.accept_gate,
        )
    except OpenHandsError as exc:
        raise HTTPException(status_code=503, detail=str(exc)) from exc
    return result.as_dict()
