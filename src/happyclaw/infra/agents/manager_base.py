"""Attribute contract shared by the AgentManager mixins."""

from __future__ import annotations

import asyncio
from contextlib import AbstractAsyncContextManager
from pathlib import Path
from typing import TYPE_CHECKING, Any

if TYPE_CHECKING:
    from collections.abc import Sequence

    from happyclaw_harness import HarnessAgent, HarnessAgentConfig, HarnessAgentManager

    from happyclaw.config import HappyClawConfig
    from happyclaw.infra.agents.connectors import ConnectorCoordinator
    from happyclaw.infra.agents.dsh_runtime import DshRuntime
    from happyclaw.infra.agents.experts.catalog import ExpertCatalog
    from happyclaw.infra.agents.memory.slim import MemorySlimCoordinator
    from happyclaw.infra.agents.plugins.manager import PluginManager
    from happyclaw.infra.agents.providers import HostModelFactory, ProviderStore
    from happyclaw.infra.agents.providers.health import ModelHealthRegistry
    from happyclaw.infra.agents.security import SecuritySettingsStore, ToolGuardRulesStore
    from happyclaw.infra.agents.security.hitl_session import HitlSessionPolicyStore
    from happyclaw.infra.agents.settings.acp import ACPSettingsStore
    from happyclaw.infra.agents.settings.decision import DecisionSettingsStore
    from happyclaw.infra.agents.settings.langfuse import LangfuseSettingsStore
    from happyclaw.infra.agents.settings.media_generation import MediaGenerationSettingsStore
    from happyclaw.infra.agents.teams import TeamService
    from happyclaw.infra.connectors.service import ConnectorService
    from happyclaw.infra.cron.manager import CronManager
    from happyclaw.infra.db.repos.agents import AgentRow
    from happyclaw.infra.db.services import RepoBundle
    from happyclaw.infra.errors import HappyClawError
    from happyclaw.infra.proactive.scheduler import ProactiveCareScheduler
    from happyclaw.infra.utils.paths import PathLayout


class AgentManagerBase:
    """Declares the state :class:`~happyclaw.infra.agents.manager.AgentManager` owns.

    Cross-mixin calls are declared here as stubs so each mixin type-checks on
    its own; the mixins themselves supply the implementations and win in MRO.
    """

    _repos: RepoBundle
    _paths: PathLayout
    _config: HappyClawConfig
    _harness_manager: HarnessAgentManager | None
    _plugin_manager: PluginManager | None
    _expert_catalog: ExpertCatalog | None
    _connector_svc: ConnectorService
    _providers: ProviderStore
    _host_models: HostModelFactory
    _model_health: ModelHealthRegistry
    _tool_guard_rules: ToolGuardRulesStore
    _hitl_session_store: HitlSessionPolicyStore | None
    _security: SecuritySettingsStore
    _acp_settings: ACPSettingsStore
    _decision: DecisionSettingsStore
    _langfuse: LangfuseSettingsStore
    _media_generation: MediaGenerationSettingsStore
    _cron_manager: CronManager | None
    _proactive_scheduler: ProactiveCareScheduler | None
    _connector_user_override: dict[str, int]
    _plugin_tool_labels: dict[str, dict[str, str]]
    _teams: TeamService
    _team_processor: Any | None
    _lock: asyncio.Lock
    _agent_lifecycle_locks: dict[str, asyncio.Lock]
    _thread_execution_locks: dict[tuple[str, str], asyncio.Lock]
    # Pooled harness instances: one per (expert, project directory).
    _workspace_pool: dict[str, dict[str, str]]
    _pool_workspaces: dict[str, str]
    _pool_last_used: dict[str, float]
    _session_workspace_mw: dict[str, Any]
    memory_slim: MemorySlimCoordinator

    # Background hot-reload state.
    _reload_dirty: set[str]
    _reload_worker_running: dict[str, bool]
    _bootstrap_graph_refresh_pending: set[str]
    _bootstrap_known: dict[str, bool]

    # Invocation tracking + store reclaim state.
    _active_invocations: dict[str, int]
    _invocation_waiters: dict[str, int]
    _history_backfills: dict[str, asyncio.Event]
    _reclaim_pending: set[str]
    _reclaim_holds: dict[str, asyncio.Event]
    _reclaim_task: asyncio.Task[None] | None
    _reclaim_sweep_task: asyncio.Task[None] | None
    _reclaim_wake: asyncio.Event | None

    # -- base implementation (AgentManager)

    def resolve_workspace_dir(self, agent_id: str, *, persist_if_missing: bool = True) -> Path:
        raise NotImplementedError

    def _happyclaw_harness_or_none(self, agent_id: str) -> HarnessAgent | None:
        raise NotImplementedError

    @staticmethod
    def _is_already_registered_error(exc: BaseException) -> bool:
        raise NotImplementedError

    def _lifecycle_lock_for(self, agent_id: str) -> asyncio.Lock:
        raise NotImplementedError

    def get_row(self, agent_id: str) -> AgentRow | None:
        raise NotImplementedError

    def get_config(self, agent_id: str) -> dict[str, Any]:
        raise NotImplementedError

    def persist_harness_config(self, agent_id: str, cfg: dict[str, Any], **extra: Any) -> None:
        raise NotImplementedError

    def _preserve_internal_layout(
        self,
        agent_id: str,
        cfg: dict[str, Any],
        *,
        pin_workspace_dir: bool = False,
    ) -> dict[str, Any]:
        raise NotImplementedError

    def _schedule_reload(self, agent_id: str) -> None:
        raise NotImplementedError

    async def reload_all(self) -> None:
        raise NotImplementedError

    async def reload(self, agent_id: str) -> None:
        raise NotImplementedError

    def _assert_agent_name_available(
        self,
        user_id: int | None,
        name: str,
        *,
        exclude_agent_id: str | None = None,
    ) -> None:
        raise NotImplementedError

    async def _complete_create_bootstrap(self, row: AgentRow) -> None:
        raise NotImplementedError

    async def _start_agent(
        self, row: AgentRow, *, init_workspace: bool = True
    ) -> HarnessAgent | None:
        raise NotImplementedError

    async def _seed_expert_template(self, row: AgentRow, template_name: str) -> None:
        raise NotImplementedError

    def _assert_model_ref(self, user_id: int, model_ref: str | None) -> None:
        raise NotImplementedError

    def _assert_named_storage_backends(self, user_id: int, backend: Any) -> None:
        raise NotImplementedError

    def _assert_skill_packages_visible(self, user_id: int, package_ids: list[str]) -> None:
        raise NotImplementedError

    def validate_knowledge_base_ids(self, user_id: int, knowledge_base_ids: list[str]) -> list[str]:
        raise NotImplementedError

    def sync_skills_disabled(self, agent_id: str, disabled: set[str]) -> None:
        raise NotImplementedError

    def sync_effective_tools_disabled(self, agent_id: str) -> None:
        raise NotImplementedError

    def strip_team_host_runtime_tools(self, agent_id: str) -> None:
        raise NotImplementedError

    def _build_harness_config(
        self,
        row: AgentRow,
        *,
        workspace_override: Path | None = None,
        plugin_backend: str | None = None,
    ) -> HarnessAgentConfig:
        raise NotImplementedError

    def _connector_uid_for(
        self,
        row: AgentRow,
        *,
        connector_user_id: int | None = None,
    ) -> int | None:
        raise NotImplementedError

    def _dsh(self) -> DshRuntime:
        raise NotImplementedError

    def _mcp(self) -> ConnectorCoordinator:
        raise NotImplementedError

    def get_agent(self, agent_id: str) -> HarnessAgent:
        raise NotImplementedError

    def _agent_config_dict(self, row: AgentRow) -> dict[str, Any]:
        raise NotImplementedError

    def is_agent_active(self, agent_id: str) -> bool:
        raise NotImplementedError

    def _backend_spec_for_row(
        self,
        row: AgentRow,
        *,
        cfg: dict[str, Any] | None = None,
        workspace_dir: Path | None = None,
    ) -> Any:
        raise NotImplementedError

    def _agently_write_interrupts(self, user_id: int | None) -> dict[str, Any]:
        raise NotImplementedError

    def _merge_agently_write_interrupts(
        self, cfg: HarnessAgentConfig, user_id: int | None
    ) -> HarnessAgentConfig:
        raise NotImplementedError

    def _apply_team_host_config(self, cfg: HarnessAgentConfig, row: Any) -> HarnessAgentConfig:
        raise NotImplementedError

    def _apply_peer_profile_metadata(
        self,
        metadata: dict[str, Any],
        agent_id: str,
        row_description: str | None,
    ) -> None:
        raise NotImplementedError

    def _backend_workspace_for_row(
        self,
        row: AgentRow,
        *,
        cfg: dict[str, Any] | None = None,
        workspace_dir: Path | None = None,
        allow_ephemeral_remote: bool = False,
    ) -> Any:
        raise NotImplementedError

    def _prepare_docker_backend(self, backend: Any, row: AgentRow) -> Any:
        raise NotImplementedError

    def _spec_is_opensandbox(self, spec: Any) -> bool:
        raise NotImplementedError

    def _resolve_configured_fallback_model_ref(self) -> str | None:
        raise NotImplementedError

    def get_thread_model(self, agent_id: str, thread_id: str) -> str | None:
        raise NotImplementedError

    def _dsh_plugin_tools(self, row: Any, *, reserved: Sequence[Any]) -> list[Any]:
        raise NotImplementedError

    def _resolve_skill_package_dirs(self, agent_id: str) -> list[str]:
        raise NotImplementedError

    def _skill_package_store(self) -> Any:
        raise NotImplementedError

    def _normalize_skills_dir_config(self, value: Any) -> list[str]:
        raise NotImplementedError

    def _backend_supports_host_skill_packages(
        self, spec: Any, *, workspace_dir: Path | None = None
    ) -> bool:
        raise NotImplementedError

    def find_agents_using_provider(self, provider_name: str) -> list[dict[str, str]]:
        raise NotImplementedError

    def _quiesce_happyclaw_memory(self, agent_id: str) -> None:
        raise NotImplementedError

    def _unavailable_error(self, agent_id: str) -> HappyClawError:
        raise NotImplementedError

    def _require_live_agent(self, agent_id: str) -> None:
        raise NotImplementedError

    def _track_invocation(self, agent_id: str) -> AbstractAsyncContextManager[None]:
        raise NotImplementedError

    def _ensure_reclaim_task(self) -> None:
        raise NotImplementedError

    async def _dispatch_agent_id(self, agent_id: str, thread_id: str) -> str:
        raise NotImplementedError

    def _apply_pending_bootstrap_graph_refresh(self, agent_id: str) -> None:
        raise NotImplementedError

    def _prepare_stream_request(self, agent_id: str, request: dict[str, Any]) -> dict[str, Any]:
        raise NotImplementedError

    def _stream_model_label(self, agent_id: str, request: dict[str, Any], thread_id: str) -> str:
        raise NotImplementedError

    async def _finalize_session_workspace(self, agent_id: str, thread_id: str) -> None:
        raise NotImplementedError

    def thread_workspace_path(self, agent_id: str, thread_id: str) -> Path | None:
        raise NotImplementedError

    def workspace_for_agent(self, agent_id: str) -> Any | None:
        raise NotImplementedError

    async def _release_pool_for_agent(self, agent_id: str) -> None:
        raise NotImplementedError

    def _agent_runtime_bundle(
        self, row: AgentRow
    ) -> tuple[HarnessAgentConfig, dict[str, Any], list[str], str]:
        raise NotImplementedError

    async def _post_start_agent(
        self,
        row: AgentRow,
        agent: HarnessAgent,
        cfg: HarnessAgentConfig,
        *,
        user_display: str = "User",
    ) -> None:
        raise NotImplementedError


__all__ = ["AgentManagerBase"]
