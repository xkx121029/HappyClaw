"""MCP forwarding surface for :class:`AgentManager`.

The manager keeps a thin facade over ``ConnectorCoordinator``: reload, cache,
name mapping, composer defaults and pre-chat preparation all delegate there.
Keeping these methods out of ``manager.py`` leaves that module to own lifecycle,
dispatch and runtime state only.

Mixed into :class:`~happyclaw.infra.agents.manager.AgentManager`; bodies are
moved verbatim, so callers and tests keep the same entry points.
"""

from __future__ import annotations

import asyncio
from typing import TYPE_CHECKING, Any

from happyclaw.infra.agents.manager_base import AgentManagerBase
from happyclaw.infra.agents.settings.profile import id_list_from_row

if TYPE_CHECKING:
    from happyclaw_harness import HarnessAgent


class AgentMcpMixin(AgentManagerBase):
    """Connector/MCP methods the manager exposes to routers and the harness."""

    async def reload_connectors(
        self,
        agent_id: str,
        *,
        connector_user_id: int | None = None,
    ) -> None:
        """Refresh connector OAuth tokens and reload harness MCP tool registrations."""
        await self._mcp().reload(agent_id, connector_user_id=connector_user_id)

    async def reload_connectors_for_user(self, user_id: int) -> None:
        await self._mcp().reload_for_user(user_id)

    def invalidate_mcp_tool_cache(self, user_id: int | None = None) -> None:
        """Drop cached custom MCP tools (one user, or all users when ``user_id`` is None)."""
        self._mcp().invalidate(user_id)

    def mcp_server_labels_for_user(self, user_id: int) -> dict[str, str]:
        return self._mcp().server_labels_for_user(user_id)

    def resolve_tool_display_name_for_chat(
        self,
        *,
        agent_id: str,
        user_id: int | None,
        tool_name: str,
        locale: str,
    ) -> str:
        return self._mcp().tool_display_name(
            agent_id=agent_id,
            user_id=user_id,
            tool_name=tool_name,
            locale=locale,
        )

    async def _server_lock(self, user_id: int, server_name: str) -> asyncio.Lock:
        return await self._mcp().server_lock(user_id, server_name)

    async def _get_or_load_mcp_tools(
        self,
        user_id: int,
        server_name: str,
        spec: dict[str, Any],
    ) -> list[Any]:
        """Load custom MCP tools once per user/server/fingerprint; share across agents."""
        return await self._mcp().get_or_load_tools(user_id, server_name, spec)

    def merge_turn_mcp_servers(
        self,
        user_id: int,
        explicit: list[str] | None,
        *,
        apply_defaults: bool | None = None,
        extra_defaults: list[str] | None = None,
        agent_owner_id: int | None = None,
    ) -> list[str] | None:
        """Resolve turn MCP servers vs default_open plus optional expert defaults."""
        return self._mcp().merge_turn_servers(
            user_id,
            explicit,
            apply_defaults=apply_defaults,
            extra_defaults=extra_defaults,
            agent_owner_id=agent_owner_id,
        )

    def present_mcp_names_for_viewer(
        self,
        owner_user_id: int,
        viewer_user_id: int,
        names: list[str],
    ) -> list[str]:
        """Catalog names a non-owner selects for this expert's stored MCP picks."""
        return self._mcp().present_names_for_viewer(owner_user_id, viewer_user_id, names)

    def align_mcp_names_to_harness(
        self,
        owner_user_id: int,
        viewer_user_id: int,
        names: list[str],
    ) -> list[str]:
        """Viewer catalog names → names registered on the expert owner's harness."""
        return self._mcp().align_names_to_harness(owner_user_id, viewer_user_id, names)

    def mcp_names_for_chips(
        self,
        owner_user_id: int,
        viewer_user_id: int,
        requested: list[str],
        harness_names: list[str],
    ) -> list[str]:
        """History-chip names for the MCP servers actually attached to the turn."""
        return self._mcp().names_for_chips(owner_user_id, viewer_user_id, requested, harness_names)

    def default_mcp_servers(self, agent_id: str) -> list[str]:
        """Composer MCP servers selected on the expert for new sessions."""
        return self._mcp().default_servers(agent_id)

    def default_knowledge_base_ids(self, agent_id: str) -> list[str]:
        """Composer knowledge bases selected on the expert for new sessions."""
        row = self._repos.agent_repo.get(agent_id)
        if row is None:
            return []
        return id_list_from_row(row, "knowledge_base_ids")

    async def prepare_chat_mcp(
        self,
        agent_id: str,
        names: list[str] | None,
        *,
        connector_user_id: int | None = None,
    ) -> list[str]:
        """Ensure requested MCP servers are configured and tools are loaded before chat.

        Returns server names that still have no loaded tools after reload/retry.
        """
        return await self._mcp().prepare_chat(agent_id, names, connector_user_id=connector_user_id)

    async def _attach_gateway_tools(
        self,
        agent: HarnessAgent,
        *,
        agent_id: str,
        user_id: int,
        server_names: list[str],
    ) -> None:
        """Add gateway connector tools to the running agent without rebuilding it.

        A rebuild would drop the harness instance (and with it the checkpointer
        pool an in-flight turn still writes to) only to run the very same
        in-process injection at the end of ``_post_start_agent``.
        """
        await self._mcp().attach_gateway_tools(
            agent,
            agent_id=agent_id,
            user_id=user_id,
            server_names=server_names,
        )


__all__ = ["AgentMcpMixin"]
