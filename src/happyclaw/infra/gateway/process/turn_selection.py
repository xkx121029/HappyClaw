"""Per-turn MCP / skill selection validation.

Domain half of a dashboard turn: given the names a client asked for, resolve
them against the connector catalogue and the agent's enabled skills, raising a
typed :class:`HappyClawError` when a name is not usable. HTTP routers and other
callers share this instead of re-implementing the checks.
"""

from __future__ import annotations

from typing import Any

from happyclaw.infra.errors import ErrorCode, HappyClawError

__all__ = ["validate_chat_mcp_servers", "validate_chat_skills"]


async def validate_chat_mcp_servers(
    server: Any,
    *,
    user_id: int,
    names: list[str] | None,
) -> list[str] | None:
    if names is None:
        return None
    if not names:
        return []
    from happyclaw.infra.connectors.service import ConnectorService  # noqa: PLC0415

    svc = ConnectorService(
        repo=server.services.repos.connector_repo,
        secret_repo=server.services.secret_repo,
        settings_repo=server.services.settings_repo,
        config=server.services.config,
    )
    try:
        return list(svc.validate_mcp_servers_for_user(user_id, names))
    except ValueError as exc:
        raise HappyClawError(ErrorCode.CONNECTOR_NOT_BOUND, str(exc)) from exc


async def validate_chat_skills(
    server: Any,
    *,
    agent_id: str,
    user: Any,
    names: list[str] | None,
) -> list[str] | None:
    """Validate per-turn skill filter for chat.

    ``None`` leaves the full skill set; ``[]`` disables all skills.
    """
    if names is None:
        return None
    assert server.app_runtime is not None
    allowed: set[str] = set()
    for summary in await server.app_runtime.agent_registry.list_skill_summaries(agent_id):
        if summary.get("enabled"):
            allowed.add(str(summary["name"]))
            slug = summary.get("slug")
            if slug:
                allowed.add(str(slug))
    bad = [n for n in names if n not in allowed]
    if bad:
        raise HappyClawError(
            ErrorCode.NOT_FOUND,
            f"skill(s) not found or disabled: {', '.join(bad)}",
        )
    return list(names)
