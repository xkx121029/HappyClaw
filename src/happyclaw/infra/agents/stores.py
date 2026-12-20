"""Exposed settings stores and paths for ``AgentManager``.

Split out of ``manager.py``. The read-only accessors that hand the manager's
settings stores and path layout to callers, plus the team-job deletion guard.
Bodies are moved verbatim.

Mixed into :class:`~happyclaw.infra.agents.manager.AgentManager`; ``_teams``,
``_providers``, ``_host_models``, ``_security``, ``_acp_settings``,
``_tool_guard_rules``, ``_langfuse``, ``_decision``, ``_media_generation``,
``_paths``, ``_harness_manager`` and ``_config`` already have stubs on
:class:`AgentManagerBase`.
"""

from __future__ import annotations

from collections.abc import Sequence
from typing import TYPE_CHECKING

from happyclaw.infra.agents.manager_base import AgentManagerBase

if TYPE_CHECKING:
    from happyclaw_harness import HarnessAgentManager

    from happyclaw.config import HappyClawConfig
    from happyclaw.infra.agents.providers import HostModelFactory, ProviderStore
    from happyclaw.infra.agents.security import SecuritySettingsStore, ToolGuardRulesStore
    from happyclaw.infra.agents.settings.acp import ACPSettingsStore
    from happyclaw.infra.agents.settings.decision import DecisionSettingsStore
    from happyclaw.infra.agents.settings.langfuse import LangfuseSettingsStore
    from happyclaw.infra.agents.settings.media_generation import MediaGenerationSettingsStore
    from happyclaw.infra.utils.paths import PathLayout


class AgentStoresMixin(AgentManagerBase):
    """Read-only access to the settings stores, paths, and harness manager."""

    # ------------------------------------------------------------------
    # Exposed stores & paths (read-only accessors)
    # ------------------------------------------------------------------

    @property
    def providers(self) -> ProviderStore:
        return self._providers

    @property
    def host_models(self) -> HostModelFactory:
        """One-shot model access outside an agent turn."""
        return self._host_models

    @property
    def security(self) -> SecuritySettingsStore:
        return self._security

    @property
    def acp_settings(self) -> ACPSettingsStore:
        return self._acp_settings

    @property
    def tool_guard_rules(self) -> ToolGuardRulesStore:
        return self._tool_guard_rules

    @property
    def langfuse(self) -> LangfuseSettingsStore:
        return self._langfuse

    @property
    def decision(self) -> DecisionSettingsStore:
        return self._decision

    @property
    def media_generation(self) -> MediaGenerationSettingsStore:
        return self._media_generation

    @property
    def paths(self) -> PathLayout:
        return self._paths

    @property
    def harness_manager(self) -> HarnessAgentManager | None:
        return self._harness_manager

    @property
    def happyclaw_config(self) -> HappyClawConfig:
        return self._config

    def assert_agents_deletable(self, agent_ids: Sequence[str]) -> None:
        """Raise when any owned agent has an in-flight team job."""
        for agent_id in agent_ids:
            self._teams.assert_can_delete_agent(agent_id)


__all__ = ["AgentStoresMixin"]
