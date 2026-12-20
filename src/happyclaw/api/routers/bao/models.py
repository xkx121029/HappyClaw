from __future__ import annotations

from typing import Any, Literal

from pydantic import BaseModel, Field


class BaoDispatchBody(BaseModel):
    """A single task dispatched by Bao.

    ``thread_id`` may be omitted: Bao then creates a fresh dashboard thread for
    the agent and delivers the task into it, so the panel does not need a
    separate create-then-send round trip.
    """

    agent_id: str = Field(min_length=1)
    thread_id: str | None = Field(
        default=None, description="Target conversation; omit to create one"
    )
    text: str = Field(min_length=1, max_length=20_000)
    route_reason: dict[str, Any] | None = Field(
        default=None, description="Router decision persisted for audit"
    )
    source: str = Field(default="bao", max_length=32)
    run_id: str | None = Field(default=None, max_length=64)


class BaoTaskImportBody(BaseModel):
    """One-time import of dispatch records kept in browser storage."""

    tasks: list[dict[str, Any]] = Field(default_factory=list, max_length=50)


class BaoChatBody(BaseModel):
    """One turn of the ongoing conversation with Bao.

    Bao answers, resolves references to earlier tasks and may dispatch through
    the same path as ``/dispatch``. It never reads files or runs commands.
    """

    text: str = Field(min_length=1, max_length=20_000)
    scope: Literal["global", "project"] = "global"
    project_key: str | None = None
    agent_id: str | None = Field(default=None, description="Manual target override")
    thread_id: str | None = None


class BaoSettingsBody(BaseModel):
    proactive_muted: bool | None = None
    name: str | None = None
    identity_set: bool | None = None
    onboarding_done: bool | None = None
    shape: str | None = None
    color: str | None = None
    body_color: str | None = None
    eye_color: str | None = None
    follow_theme: bool | None = None


class BaoRouteBody(BaseModel):
    """A user request Bao must map onto a project / expert / conversation."""

    text: str = Field(min_length=1, max_length=20_000)
    scope: Literal["global", "project"] = "global"
    project_key: str | None = None


class TaskAckBody(BaseModel):
    ids: list[str] = Field(default_factory=list, max_length=200)


class BaoPlanBody(BaseModel):
    """One requirement Bao must turn into a single-expert or team plan."""

    text: str = Field(min_length=1, max_length=20_000)
    scope: Literal["global", "project"] = "global"
    project_key: str | None = None
    allow_generated: bool = True


class BaoRunBody(BaseModel):
    """Execute a plan: one expert, or a generated expert for this run."""

    text: str = Field(min_length=1, max_length=20_000)
    scope: Literal["global", "project"] = "global"
    project_key: str | None = None
    agent_id: str | None = None
    thread_id: str | None = None
    plan: dict[str, Any] | None = None
    generated: dict[str, Any] | None = None


class BaoTeamFromPlanBody(BaseModel):
    """Create a runtime team from a plan and dispatch the requirement."""

    text: str = Field(min_length=1, max_length=20_000)
    scope: Literal["global", "project"] = "global"
    project_key: str | None = None
    name: str | None = Field(default=None, max_length=120)
    members: list[dict[str, Any]] = Field(default_factory=list)
    status: Literal["ephemeral", "saved"] = "ephemeral"
    plan: dict[str, Any] | None = None


class BaoRunAckBody(BaseModel):
    ids: list[str] = Field(default_factory=list, max_length=200)
