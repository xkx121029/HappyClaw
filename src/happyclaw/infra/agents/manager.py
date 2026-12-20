"""AgentManager — process-wide singleton managing all HarnessAgent instances."""

from __future__ import annotations

import asyncio
import logging
from contextlib import suppress
from dataclasses import dataclass, field
from typing import TYPE_CHECKING, Any

from happyclaw_harness import HarnessAgentConfig as HarnessAgentConfig
from happyclaw_harness import HarnessAgentManager

from happyclaw.i18n.domains.agents import (
    AGENT_START_TIMEOUT,
)
from happyclaw.infra.agents.agent_mcp import AgentMcpMixin
from happyclaw.infra.agents.backend_spec import AgentBackendSpecMixin
from happyclaw.infra.agents.connector_identity import AgentConnectorIdentityMixin
from happyclaw.infra.agents.crud import AgentCrudMixin
from happyclaw.infra.agents.crud import (
    validate_custom_agent_id as validate_custom_agent_id,
)
from happyclaw.infra.agents.dispatch import AgentDispatchMixin
from happyclaw.infra.agents.dsh_thin import AgentDshThinMixin
from happyclaw.infra.agents.harness_config import (
    _HARNESS_AGENT_CONFIG_FIELDS,
    AgentHarnessConfigMixin,
)
from happyclaw.infra.agents.harness_config import (
    _memory_extract_settings as _memory_extract_settings,
)
from happyclaw.infra.agents.harness_config import (
    _search_tools as _search_tools,
)
from happyclaw.infra.agents.harness_config import (
    skills_disabled_set as skills_disabled_set,
)
from happyclaw.infra.agents.invocation import AgentInvocationMixin
from happyclaw.infra.agents.lifecycle import AgentLifecycleMixin
from happyclaw.infra.agents.manager_base import AgentManagerBase
from happyclaw.infra.agents.memory.slim import MemorySlimCoordinator
from happyclaw.infra.agents.memory_maintenance import AgentMemoryMaintenanceMixin
from happyclaw.infra.agents.peer import AgentPeerMixin
from happyclaw.infra.agents.plugins.mcp_bind import bind_custom_mcp_tools
from happyclaw.infra.agents.pool import AgentPoolMixin
from happyclaw.infra.agents.providers import HostModelFactory, ProviderStore
from happyclaw.infra.agents.providers.health import ModelHealthRegistry
from happyclaw.infra.agents.reads import AgentReadsMixin
from happyclaw.infra.agents.reload import AgentReloadMixin
from happyclaw.infra.agents.runtime_access import AgentRuntimeMixin
from happyclaw.infra.agents.security import SecuritySettingsStore, ToolGuardRulesStore
from happyclaw.infra.agents.security.hitl_session import HitlSessionPolicyStore
from happyclaw.infra.agents.settings.acp import ACPSettingsStore
from happyclaw.infra.agents.settings.decision import DecisionSettingsStore
from happyclaw.infra.agents.settings.langfuse import LangfuseSettingsStore
from happyclaw.infra.agents.settings.media_generation import MediaGenerationSettingsStore
from happyclaw.infra.agents.settings.profile import (
    skill_package_ids_list as skill_package_ids_list,
)
from happyclaw.infra.agents.settings_persistence import AgentSettingsMixin
from happyclaw.infra.agents.skill_packages import AgentSkillPackageMixin
from happyclaw.infra.agents.skills_tools import AgentSkillToolsMixin
from happyclaw.infra.agents.startup import AgentStartupMixin
from happyclaw.infra.agents.store_reclaim import AgentStoreReclaimMixin
from happyclaw.infra.agents.stores import AgentStoresMixin
from happyclaw.infra.agents.thread_models import AgentThreadModelMixin
from happyclaw.infra.agents.workspace_config import AgentWorkspaceConfigMixin
from happyclaw.infra.connectors.service import ConnectorService
from happyclaw.infra.errors import ErrorCode, HappyClawError

if TYPE_CHECKING:
    from happyclaw.config import HappyClawConfig
    from happyclaw.infra.agents.experts.catalog import ExpertCatalog
    from happyclaw.infra.agents.plugins.manager import PluginManager
    from happyclaw.infra.cron.manager import CronManager
    from happyclaw.infra.db.services import RepoBundle
    from happyclaw.infra.proactive.scheduler import ProactiveCareScheduler
    from happyclaw.infra.utils.paths import PathLayout

logger = logging.getLogger(__name__)


def _model_retry_on_failure(
    exc: Exception,
    *,
    agent_id: str = "",
    manager: AgentManager | None = None,
) -> str:
    # Legacy formatter for callers that explicitly request a recovery prompt.
    # Active agents use on_failure="error"; their entry points log the exception.
    from happyclaw.i18n.domains.stream import exception_display_message, model_retry_failure_prompt
    from happyclaw.infra.agents.security.hitl_session import current_hitl_thread_id
    from happyclaw.infra.metrics import METRICS
    from happyclaw.infra.utils.turn_failure import current_turn_model, log_turn_failure

    thread_id = current_hitl_thread_id() or ""
    model = current_turn_model()
    if not model and manager is not None and agent_id and thread_id:
        with suppress(Exception):
            model = manager.get_thread_model(agent_id, thread_id) or ""
    if not model and manager is not None and agent_id:
        with suppress(Exception):
            row = manager.get_row(agent_id)
            if row is not None:
                model = (row.default_model or "").strip()
    log_turn_failure(
        "model_retry",
        detail=exception_display_message(exc),
        agent_id=agent_id,
        thread_id=thread_id,
        model=model,
        exc=exc,
        level=logging.ERROR,
    )
    METRICS.inc("stream_errors_total")
    return model_retry_failure_prompt(exc, "en")


# One hung remote backend must not block ``happyclaw run`` from serving HTTP.
_AGENT_BOOT_START_TIMEOUT = 60.0

_MEMORY_NS_PREFIX = "agent_"


def tools_disabled_set(cfg: dict[str, Any]) -> set[str]:
    """Return disabled built-in tool names from agent config (critical stripped)."""
    from happyclaw.infra.agents.settings.tool_catalog import (
        tools_disabled_set as _tools_disabled_set,
    )

    return _tools_disabled_set(cfg)


def memory_extract_supported_options() -> list[str]:
    """Call options supported by the installed harness, for the settings UI."""
    fields = {
        "memory_capture_enabled": "memory_capture_enabled",
        "memory_recall_inject_enabled": "memory_recall_inject_enabled",
        "extract_max_tokens": "memory_extract_max_tokens",
        "extract_light_timeout_s": "memory_aux_light_timeout_s",
        "extract_heavy_timeout_s": "memory_aux_heavy_timeout_s",
        "extract_thinking": "memory_aux_thinking",
        "extract_extra_body": "memory_aux_extra_body",
        "extract_max_retries": "memory_aux_max_retries",
        "extract_retry_backoff_s": "memory_aux_retry_backoff_s",
    }
    return [key for key, field in fields.items() if field in _HARNESS_AGENT_CONFIG_FIELDS]


# ---------------------------------------------------------------------------
# Data types
# ---------------------------------------------------------------------------


@dataclass
class AgentCreateSpec:
    """Input for :meth:`AgentManager.create`."""

    name: str
    agent_id: str | None = None
    user_id: int | None = None
    description: str | None = None
    persona_mbti: str | None = None
    default_model: str | None = None
    system_prompt: str | None = None
    icon: str | None = None
    template_name: str | None = None
    is_shared: bool = False
    icon_name: str | None = None
    icon_url: str | None = None
    color: str | None = None
    skill_package_ids: list[str] | None = None
    published_expert_id: str | None = None
    welcome_message: str | None = None
    knowledge_base_ids: list[str] | None = None
    mcp_servers: list[str] | None = None
    runtime_config: dict[str, Any] = field(default_factory=dict)
    config: dict[str, Any] = field(default_factory=dict)
    kind: str = "expert"
    member_ids: list[str] = field(default_factory=list)
    bao_scope: str | None = None
    capabilities: dict[str, Any] | None = None
    visibility: str = "library"
    origin: str = "manual"


_bind_custom_mcp_tools = bind_custom_mcp_tools


# ---------------------------------------------------------------------------
# AgentManager
# ---------------------------------------------------------------------------


class AgentManager(
    AgentHarnessConfigMixin,
    AgentInvocationMixin,
    AgentLifecycleMixin,
    AgentReloadMixin,
    AgentPoolMixin,
    AgentStoreReclaimMixin,
    AgentSkillPackageMixin,
    AgentMemoryMaintenanceMixin,
    AgentSettingsMixin,
    AgentCrudMixin,
    AgentSkillToolsMixin,
    AgentWorkspaceConfigMixin,
    AgentBackendSpecMixin,
    AgentDshThinMixin,
    AgentMcpMixin,
    AgentDispatchMixin,
    AgentPeerMixin,
    AgentReadsMixin,
    AgentRuntimeMixin,
    AgentThreadModelMixin,
    AgentStartupMixin,
    AgentStoresMixin,
    AgentConnectorIdentityMixin,
    AgentManagerBase,
):
    """Process-wide singleton: owns harness HarnessAgentManager + all HarnessAgent instances.

    On boot, loads all enabled agents from the DB and registers them with the
    harness HarnessAgentManager. Provides CRUD that stays in sync between DB and runtime.

    Row data is always read directly from the DB — no in-process row cache —
    so callers always see the latest persisted state.

    Public surface (by concern):
      - Lifecycle: boot / shutdown, start / stop individual agents
      - CRUD: create / update / delete
      - Reads: get_row, list_*, get_config, resolve_user_agent
      - Runtime: get_agent, stream / call / HITL / thread model
      - Hot-reload: reload*, on_provider_changed, reload_happyclaw_harnesss
      - Connectors: reload_connectors*, prepare_chat_mcp
      - Settings stores: langfuse, security, acp_settings, tool_guard_rules, providers
    """

    # ------------------------------------------------------------------
    # Lifecycle — construction, wiring, boot / shutdown
    # ------------------------------------------------------------------

    def __init__(
        self,
        *,
        repos: RepoBundle,
        paths: PathLayout,
        config: HappyClawConfig | None = None,
        expert_catalog: ExpertCatalog | None = None,
        plugin_manager: PluginManager | None = None,
    ) -> None:
        self._repos = repos
        self._paths = paths
        from happyclaw.config import HappyClawConfig as _HappyClawConfig  # noqa: PLC0415

        self._config = config or _HappyClawConfig()
        self._expert_catalog = expert_catalog
        self._plugin_manager = plugin_manager
        self._cron_manager: CronManager | None = None
        self._proactive_scheduler: ProactiveCareScheduler | None = None
        self._team_processor: Any | None = None
        self._hitl_session_store: HitlSessionPolicyStore | None = None
        from happyclaw.infra.agents.teams import TeamJobTracker, TeamService

        self._team_jobs = TeamJobTracker()
        self._teams = TeamService(
            repos,
            self._team_jobs,
            workspace_for=self.workspace_for_agent,
        )
        self._harness_manager: HarnessAgentManager | None = None
        # Pooled harness instances: one per (expert, project directory). The
        # base agent_id keeps the legacy/single-workspace instance.
        self._workspace_pool: dict[str, dict[str, str]] = {}
        self._pool_workspaces: dict[str, str] = {}
        self._pool_last_used: dict[str, float] = {}
        # Base-agent middleware that notices the first user file a conversation
        # creates while it still has no workspace (spec §3.2).
        self._session_workspace_mw: dict[str, Any] = {}
        self.memory_slim = MemorySlimCoordinator(self)
        self._lock = asyncio.Lock()
        # Serialize start/reload per agent so parallel provider reloads cannot
        # double-register the same harness id ("already exists in the registry").
        self._agent_lifecycle_locks: dict[str, asyncio.Lock] = {}
        # Serialize harness execution per thread. Dashboard turns are queued by
        # the channel debounce lock, but POST /chat/hitl/resume (and cron)
        # drive the same checkpoint without it — two concurrent executions on
        # one thread interleave LangGraph checkpoint writes.
        self._thread_execution_locks: dict[tuple[str, str], asyncio.Lock] = {}
        # Opt-in DSH stages (S8 model adapter, S2 tools, exec grants) live in
        # their own coordinator: default-off must not import the DSH tree.
        from happyclaw.infra.agents.dsh_runtime import DshRuntime  # noqa: PLC0415

        self.dsh = DshRuntime(self)
        self._active_invocations: dict[str, int] = {}
        self._invocation_waiters: dict[str, int] = {}
        self._history_backfills: dict[str, asyncio.Event] = {}
        # Agents whose SQLite file should be rebuilt once they are idle.
        self._reclaim_pending: set[str] = set()
        self._reclaim_holds: dict[str, asyncio.Event] = {}
        self._reclaim_task: asyncio.Task[None] | None = None
        self._reclaim_sweep_task: asyncio.Task[None] | None = None
        self._reclaim_wake: asyncio.Event | None = None
        self._reload_dirty: set[str] = set()
        self._reload_worker_running: dict[str, bool] = {}
        self._bootstrap_graph_refresh_pending: set[str] = set()
        # Completion latch set by the bootstrap callback. Do not cache False:
        # the middleware can complete between dashboard polls.
        self._bootstrap_known: dict[str, bool] = {}
        # Chat user id used to resolve connectors when agent.user_id is NULL (shared agents).
        self._connector_user_override: dict[str, int] = {}
        self._langfuse = LangfuseSettingsStore(
            settings_repo=repos.settings_repo,
            secret_repo=repos.secret_repo,
        )
        self._decision = DecisionSettingsStore(
            settings_repo=repos.settings_repo,
            secret_repo=repos.secret_repo,
        )
        self._media_generation = MediaGenerationSettingsStore(
            settings_repo=repos.settings_repo,
            secret_repo=repos.secret_repo,
        )
        self._security = SecuritySettingsStore(settings_repo=repos.settings_repo)
        self._acp_settings = ACPSettingsStore(
            settings_repo=repos.settings_repo,
            agents_repo=repos.agent_repo,
        )
        self._tool_guard_rules = ToolGuardRulesStore(paths=paths, settings=repos.settings_repo)
        self._providers = ProviderStore(
            provider_repo=repos.provider_repo,
        )
        self._host_models = HostModelFactory()
        self._model_health = ModelHealthRegistry()
        self._connector_svc = ConnectorService(
            repo=repos.connector_repo,
            secret_repo=repos.secret_repo,
            settings_repo=repos.settings_repo,
            config=self._config,
        )
        # User-scoped MCP tool cache and pre-chat connector prep live in the
        # connector coordinator; attach it eagerly so the first call is cheap.
        from happyclaw.infra.agents.connectors import ConnectorCoordinator  # noqa: PLC0415

        self.connectors = ConnectorCoordinator(self)
        # Sanitized plugin tool name → original label (per agent, rebuilt on reload).
        self._plugin_tool_labels: dict[str, dict[str, str]] = {}

    def replace_persistence(self, repos: RepoBundle, config: HappyClawConfig) -> None:
        """Retarget repos/config and rebuild settings stores after control-plane rebind."""
        self._repos = repos
        self._config = config
        self._langfuse = LangfuseSettingsStore(
            settings_repo=repos.settings_repo,
            secret_repo=repos.secret_repo,
        )
        self._decision = DecisionSettingsStore(
            settings_repo=repos.settings_repo,
            secret_repo=repos.secret_repo,
        )
        self._media_generation = MediaGenerationSettingsStore(
            settings_repo=repos.settings_repo,
            secret_repo=repos.secret_repo,
        )
        self._security = SecuritySettingsStore(settings_repo=repos.settings_repo)
        self._acp_settings = ACPSettingsStore(
            settings_repo=repos.settings_repo,
            agents_repo=repos.agent_repo,
        )
        self._tool_guard_rules = ToolGuardRulesStore(
            paths=self._paths, settings=repos.settings_repo
        )
        self._providers = ProviderStore(provider_repo=repos.provider_repo)
        self._connector_svc = ConnectorService(
            repo=repos.connector_repo,
            secret_repo=repos.secret_repo,
            settings_repo=repos.settings_repo,
            config=self._config,
        )

    def set_cron_manager(self, cron_manager: CronManager) -> None:
        """Attach the process-wide CronManager (must be set before boot())."""
        self._cron_manager = cron_manager

    def set_proactive_scheduler(self, scheduler: ProactiveCareScheduler) -> None:
        """Attach the process-wide proactive-care scheduler (optional; used after create/delete)."""
        self._proactive_scheduler = scheduler

    def set_team_processor(self, team_processor: Any | None) -> None:
        """Attach harness TeamProcessor (GlobalProcessor); required before boot()."""
        self._team_processor = team_processor
        if self._harness_manager is not None:
            self._install_team_host_dispatch()

    def set_hitl_session_store(self, store: HitlSessionPolicyStore | None) -> None:
        """Attach the thread-scoped HITL bypass store (set before boot())."""
        self._hitl_session_store = store

    def _mcp(self) -> Any:
        """Connector/MCP coordinator, created on demand for partially built managers."""
        from happyclaw.infra.agents.connectors import attach_connector_coordinator  # noqa: PLC0415

        return attach_connector_coordinator(self)

    @property
    def teams(self) -> Any:
        return self._teams

    async def boot(self, *, restore_agents: bool = True) -> None:
        """Wire the harness, then (optionally) start every persisted agent.

        ``restore_agents=False`` leaves agent start-up to :meth:`restore_agents`
        so ``happyclaw run`` can bind the socket first: a harness graph compile can
        take tens of seconds (and hard-times-out at 60s), which used to delay
        ``/api/health`` by the same amount.
        """
        self._tool_guard_rules.ensure_seeded()
        providers = self._providers.build_harness_configs()
        self._harness_manager = HarnessAgentManager(
            providers=providers,
            langfuse=self._langfuse.harness_config(),
            team_processor=self._team_processor,
            file_logging=False,
        )
        self._host_models.sync(providers)
        if self._harness_manager is not None:
            self._harness_manager.team.bind_peer_enrich(self._refresh_peer_entry)
            proc = self._team_processor
            if proc is not None:
                prepare = getattr(proc, "prepare_peer_session", None)
                after = getattr(proc, "record_peer_turn", None)
                if prepare is not None or after is not None:
                    self._harness_manager.team.bind_peer_session(prepare=prepare, after=after)
            self._install_team_host_dispatch()
            from happyclaw.infra.agents.teams.team_manager import (  # noqa: PLC0415
                wire_shared_member_peers,
            )

            wire_shared_member_peers(
                self._harness_manager.team,
                load_agent=self.get_row,
                load_user=self._repos.user_repo.get,
            )
            self._harness_manager.set_security_policy(self._security.harness_policy())

        self._install_dsh_llm()

        if restore_agents:
            await self.restore_agents()

    async def restore_agents(self) -> None:
        """Start every persisted agent that is not explicitly stopped.

        Each start is bounded by ``_AGENT_BOOT_START_TIMEOUT``; a timeout marks
        the row ``failed`` and boot continues. Safe to call after the socket is
        bound — ``_start_agent`` is guarded by a per-agent lifecycle lock.
        """
        rows = self._repos.agent_repo.list_all(include_disabled=False)
        for row in rows:
            if row.last_state == "stopped":
                continue
            try:
                await asyncio.wait_for(
                    self._start_agent(row),
                    timeout=_AGENT_BOOT_START_TIMEOUT,
                )
            except TimeoutError:
                if self._happyclaw_harness_or_none(row.agent_id) is not None:
                    self._repos.agent_repo.set_state(row.agent_id, "running", error=None)
                    logger.warning(
                        "Agent %s start exceeded %.0fs but is already registered",
                        row.agent_id,
                        _AGENT_BOOT_START_TIMEOUT,
                    )
                    continue
                logger.error(
                    "Agent %s start timed out after %.0fs; continuing boot",
                    row.agent_id,
                    _AGENT_BOOT_START_TIMEOUT,
                )
                self._repos.agent_repo.set_state(
                    row.agent_id,
                    "failed",
                    error=AGENT_START_TIMEOUT,
                )

    async def shutdown(self) -> None:
        # The idle sweep reads the control-plane DB on a worker thread. Cancelling
        # that task does not stop the read, so wait for it to return before the
        # caller closes the shared connection.
        sweep_task = self._reclaim_sweep_task
        self._reclaim_sweep_task = None
        if sweep_task is not None and not sweep_task.done():
            try:
                await sweep_task
            except Exception:
                logger.warning("idle reclaim sweep failed during shutdown", exc_info=True)
        self._reclaim_pending.clear()
        reclaim_task = self._reclaim_task
        self._reclaim_task = None
        if reclaim_task is not None and not reclaim_task.done():
            reclaim_task.cancel()
            with suppress(asyncio.CancelledError):
                await reclaim_task
        await self.memory_slim.close()
        async with self._lock:
            if self._harness_manager:
                try:
                    # Drain SQLite workers before the owning event loop can close.
                    await self._harness_manager.aclose()
                except Exception:
                    logger.exception("harness_manager.aclose() failed")
                self._harness_manager = None
            self._host_models.close()

    # ------------------------------------------------------------------
    # Internal — validation
    # ------------------------------------------------------------------

    def _assert_agent_name_available(
        self,
        user_id: int | None,
        name: str,
        *,
        exclude_agent_id: str | None = None,
    ) -> None:
        if user_id is None:
            return
        for row in self._repos.agent_repo.list_by_user(user_id):
            if row.name == name and row.agent_id != exclude_agent_id:
                raise HappyClawError(
                    ErrorCode.AGENT_NAME_TAKEN,
                    f"agent name {name!r} already in use",
                )
