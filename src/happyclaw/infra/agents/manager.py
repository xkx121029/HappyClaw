"""AgentManager — process-wide singleton managing all HarnessAgent instances."""

from __future__ import annotations

import asyncio
import json
import logging
from collections.abc import AsyncIterator, Sequence
from contextlib import asynccontextmanager, suppress
from dataclasses import dataclass, field, replace
from pathlib import Path
from typing import TYPE_CHECKING, Any, cast

from happyclaw_harness import HarnessAgent, HarnessAgentConfig, HarnessAgentManager
from happyclaw_harness.registry import AgentEntry

from happyclaw.i18n.domains.agents import (
    AGENT_START_TIMEOUT,
)
from happyclaw.infra.agents.backend_spec import AgentBackendSpecMixin
from happyclaw.infra.agents.crud import AgentCrudMixin
from happyclaw.infra.agents.crud import (
    validate_custom_agent_id as validate_custom_agent_id,
)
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
from happyclaw.infra.agents.lifecycle import AgentLifecycleMixin
from happyclaw.infra.agents.manager_base import AgentManagerBase
from happyclaw.infra.agents.memory.slim import MemorySlimCoordinator
from happyclaw.infra.agents.memory_maintenance import AgentMemoryMaintenanceMixin
from happyclaw.infra.agents.plugins.mcp_bind import bind_custom_mcp_tools
from happyclaw.infra.agents.pool import AgentPoolMixin, _norm_path
from happyclaw.infra.agents.providers import HostModelFactory, ProviderStore
from happyclaw.infra.agents.providers.health import ModelHealthRegistry
from happyclaw.infra.agents.reads import AgentReadsMixin
from happyclaw.infra.agents.reload import AgentReloadMixin
from happyclaw.infra.agents.security import SecuritySettingsStore, ToolGuardRulesStore
from happyclaw.infra.agents.security.hitl_session import (
    HitlSessionPolicyStore,
    hitl_thread_scope,
    thread_id_from_request,
)
from happyclaw.infra.agents.settings.acp import ACPSettingsStore
from happyclaw.infra.agents.settings.decision import DecisionSettingsStore
from happyclaw.infra.agents.settings.langfuse import LangfuseSettingsStore
from happyclaw.infra.agents.settings.media_generation import MediaGenerationSettingsStore
from happyclaw.infra.agents.settings.profile import (
    id_list_from_row,
    overlay_skill_package_ids,
    parse_config_json,
)
from happyclaw.infra.agents.settings.profile import (
    skill_package_ids_list as skill_package_ids_list,
)
from happyclaw.infra.agents.settings.runtime_limits import (
    apply_agent_runtime_to_stream_request,
)
from happyclaw.infra.agents.settings_persistence import AgentSettingsMixin
from happyclaw.infra.agents.skill_packages import AgentSkillPackageMixin
from happyclaw.infra.agents.skills_tools import AgentSkillToolsMixin
from happyclaw.infra.agents.store_reclaim import AgentStoreReclaimMixin
from happyclaw.infra.agents.workspace_config import AgentWorkspaceConfigMixin
from happyclaw.infra.connectors.service import ConnectorService
from happyclaw.infra.dsh.switches import (
    skills_prompts_enabled as dsh_skills_prompts_enabled,
)
from happyclaw.infra.errors import ErrorCode, HappyClawError
from happyclaw.infra.utils.turn_failure import turn_model_scope

if TYPE_CHECKING:
    from happyclaw.config import HappyClawConfig
    from happyclaw.infra.agents.experts.catalog import ExpertCatalog
    from happyclaw.infra.agents.plugins.manager import PluginManager
    from happyclaw.infra.cron.manager import CronManager
    from happyclaw.infra.db.repos.agents import AgentRow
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
    from happyclaw.infra.agents.settings.tool_catalog import tools_disabled_set as _tools_disabled_set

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


async def _fill_missing_subagent_colors(agent: Any, rows: list[dict[str, Any]]) -> None:
    """Copy ``color`` from workspace frontmatter when harness omitted it."""
    missing = [row for row in rows if not str(row.get("color") or "").strip() and row.get("path")]
    if not missing:
        return
    workspace = getattr(agent, "workspace", None)
    aread = getattr(workspace, "aread_text", None)
    if not callable(aread):
        return
    from happyclaw.infra.utils.frontmatter import parse_frontmatter

    for row in missing:
        path = str(row.get("path") or "")
        try:
            text = await aread(path)
        except (OSError, TypeError, ValueError):
            continue
        if not isinstance(text, str) or not text:
            continue
        meta, _body = parse_frontmatter(text)
        color = str(meta.get("color") or "").strip()
        if color:
            row["color"] = color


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


_bind_custom_mcp_tools = bind_custom_mcp_tools


# ---------------------------------------------------------------------------
# AgentManager
# ---------------------------------------------------------------------------


class AgentManager(
    AgentHarnessConfigMixin,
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
    AgentReadsMixin,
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

    def set_dsh_transport_factory(self, factory: Any | None) -> None:
        """Override the S8 DSH transport factory (set before boot(); optional)."""
        self._dsh().set_transport_factory(factory)

    def _dsh(self) -> Any:
        """DSH coordinator, created on demand for partially built managers."""
        from happyclaw.infra.agents.dsh_runtime import attach_dsh_runtime  # noqa: PLC0415

        return attach_dsh_runtime(self)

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

    def _dsh_prompt_store(self) -> Any:
        """Return the DSH session-cursor store, importing it on first use."""
        return self._dsh().prompt_store()

    def _install_dsh_llm(self) -> None:
        """Wire the S8 model adapter into the harness factory when enabled."""
        self._dsh().install_llm()

    def dsh_llm_status(self) -> dict[str, Any]:
        """Read-only snapshot of the S8 adapter wiring (which refs, why)."""
        return self._dsh().llm_status()

    def register_dsh_tool_provider(self, plugin_id: str, provider: Any) -> None:
        """Register the tool body provider for one ``dsh:<native>`` plugin (S2)."""
        self._dsh().register_tool_provider(plugin_id, provider)

    def dsh_tools_status(self) -> dict[str, Any]:
        """Read-only view of the last S2 assembly: mounted tools + skip reasons."""
        return self._dsh().tools_status()

    def _dsh_sandbox_root(self, row: Any) -> Any:
        """Workspace the DSH sandbox confines calls to, or None if unresolvable.

        Stays on the manager (rather than the DSH coordinator) because callers
        and tests patch this hook to simulate an unresolvable workspace.
        """
        try:
            from happyclaw.infra.agents.memory.thread_cleanup import workspace_for_agent_row  # noqa: PLC0415

            return workspace_for_agent_row(row, paths=self._paths)
        except Exception as exc:  # noqa: BLE001 - tool assembly must not fail here
            logger.warning("DSH sandbox workspace unavailable: %s", exc)
            return None

    def _dsh_runtime_tools(self, sandbox_root: Any) -> dict[str, Any]:
        """S10 exec grants for this agent; empty unless the stage is on."""
        return self._dsh()._runtime_tools(sandbox_root)

    def _dsh_plugin_tools(self, row: Any, *, reserved: Sequence[Any]) -> list[Any]:
        """Assemble read-only DSH tools for one agent (called only when enabled)."""
        return self._dsh().plugin_tools(row, reserved=reserved)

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
        # The idle sweep reads the control-plane DB on a worker thread. Wait for
        # that read to finish before the caller closes the shared connection.
        sweep = self._reclaim_sweep_task
        self._reclaim_sweep_task = None
        if sweep is not None and not sweep.done():
            try:
                await sweep
            except Exception:
                logger.warning("idle reclaim sweep failed during shutdown", exc_info=True)
        self._reclaim_pending.clear()
        # The idle sweep runs list_all on a worker thread. Cancelling that
        # task does not stop the thread, so wait until the scan returns before
        # the caller closes the control-plane connection.
        sweep_task = self._reclaim_sweep_task
        self._reclaim_sweep_task = None
        if sweep_task is not None and not sweep_task.done():
            await sweep_task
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

    def _thread_execution_lock(self, agent_id: str, thread_id: str) -> asyncio.Lock:
        key = (agent_id, thread_id)
        lock = self._thread_execution_locks.get(key)
        if lock is None:
            lock = asyncio.Lock()
            self._thread_execution_locks[key] = lock
        return lock

    # ------------------------------------------------------------------
    # Bootstrap state — runtime handle + cached flag
    # ------------------------------------------------------------------

    def is_bootstrapped(self, agent_id: str) -> bool:
        """Whether onboarding has completed for a running agent."""
        from happyclaw.infra.agents.teams import is_team_agent  # noqa: PLC0415

        # Team hosts skip BOOTSTRAP.md; they are ready as soon as the row exists.
        if is_team_agent(self.get_row(agent_id)):
            return True
        try:
            agent = self.get_agent(agent_id)
        except HappyClawError:
            return False
        if self._bootstrap_known.get(agent_id) is True:
            return True
        try:
            known = agent.is_bootstrapped()
        except HappyClawError:
            return False
        except Exception:
            logger.warning(
                "bootstrap check failed for agent %s; assuming bootstrapped",
                agent_id,
                exc_info=True,
            )
            return True
        if known:
            self._bootstrap_known[agent_id] = True
        return known

    # ------------------------------------------------------------------
    # Runtime access — live HarnessAgent handle
    # ------------------------------------------------------------------

    def get_agent(self, agent_id: str) -> HarnessAgent:
        """Return the live HarnessAgent for agent_id (ULID).

        Raises:
            AGENT_NOT_FOUND — no such agent row
            AGENT_FAILED — agent exists but last start failed
            AGENT_NOT_RUNNING — agent exists but is not loaded in harness
        """
        if self._harness_manager is None:
            raise self._unavailable_error(agent_id)
        try:
            return self._harness_manager.get_agent(agent_id).agent
        except KeyError:
            raise self._unavailable_error(agent_id) from None

    def _unavailable_error(self, agent_id: str) -> HappyClawError:
        """Map a missing live harness handle to the right public error code."""
        row = self.get_row(agent_id)
        if row is None:
            return HappyClawError(ErrorCode.AGENT_NOT_FOUND, f"agent {agent_id!r} not found")
        state = (row.last_state or "").strip().lower()
        if state in ("failed", "error"):
            return HappyClawError(ErrorCode.AGENT_FAILED, f"agent {agent_id!r} failed to start")
        if state in ("created", "starting") and not self._has_usable_model(row):
            # First run with no provider: an actionable "add a model" hint beats
            # the generic "expert is not enabled" copy.
            return HappyClawError(
                ErrorCode.AGENT_NO_MODEL,
                f"agent {agent_id!r} has no model configured",
            )
        return HappyClawError(ErrorCode.AGENT_NOT_RUNNING, f"agent {agent_id!r} not running")

    def ensure_dispatchable(self, agent_id: str) -> None:
        """Fail before the harness registry raises ``KeyError``.

        ``happyclaw_harness`` indexes its registry directly when a turn is
        dispatched, so an agent that never started surfaces as
        ``KeyError: 'main'`` and the UI shows a raw model error. Callers check
        here before enqueueing a turn to convert that into the public
        ``AGENT_NO_MODEL`` / ``AGENT_NOT_RUNNING`` 409 with actionable copy.
        """
        self.get_agent(agent_id)

    def _require_live_agent(self, agent_id: str) -> None:
        """Last-moment guard inside ``stream`` / ``call`` / ``resume_hitl``."""
        self.ensure_dispatchable(agent_id)

    def _has_usable_model(self, row: AgentRow) -> bool:
        if self._harness_manager is not None and self._harness_manager.shared_factory is not None:
            return True
        return bool((row.default_model or "").strip())

    def assert_agents_deletable(self, agent_ids: Sequence[str]) -> None:
        """Raise when any owned agent has an in-flight team job."""
        for agent_id in agent_ids:
            self._teams.assert_can_delete_agent(agent_id)

    # ------------------------------------------------------------------
    # Chat / invoke — stream, call, HITL, thread model overrides
    # ------------------------------------------------------------------

    def is_agent_active(self, agent_id: str) -> bool:
        """Whether the agent is currently executing a user-visible invocation."""
        return self._active_invocations.get(agent_id, 0) > 0

    def try_begin_history_backfill(self, agent_id: str) -> bool:
        """Reserve an idle agent for one history backfill without racing a new turn."""
        if (
            self.is_agent_active(agent_id)
            or self._invocation_waiters.get(agent_id, 0) > 0
            or agent_id in self._history_backfills
        ):
            return False
        self._history_backfills[agent_id] = asyncio.Event()
        return True

    def end_history_backfill(self, agent_id: str) -> None:
        """Release one history-backfill reservation and wake waiting invocations."""
        event = self._history_backfills.pop(agent_id, None)
        if event is not None:
            event.set()

    async def _begin_invocation(self, agent_id: str) -> None:
        self._invocation_waiters[agent_id] = self._invocation_waiters.get(agent_id, 0) + 1
        try:
            while True:
                event = self._history_backfills.get(agent_id) or self._reclaim_holds.get(agent_id)
                if event is None:
                    break
                await event.wait()
        finally:
            waiting = self._invocation_waiters.get(agent_id, 1) - 1
            if waiting > 0:
                self._invocation_waiters[agent_id] = waiting
            else:
                self._invocation_waiters.pop(agent_id, None)
        self._active_invocations[agent_id] = self._active_invocations.get(agent_id, 0) + 1

    def _end_invocation(self, agent_id: str) -> None:
        active = self._active_invocations.get(agent_id, 1) - 1
        if active > 0:
            self._active_invocations[agent_id] = active
        else:
            self._active_invocations.pop(agent_id, None)
            if agent_id in self._reclaim_pending:
                self._ensure_reclaim_task()

    @asynccontextmanager
    async def _track_invocation(self, agent_id: str) -> AsyncIterator[None]:
        await self._begin_invocation(agent_id)
        try:
            yield
        finally:
            self._end_invocation(agent_id)

    # ------------------------------------------------------------------
    # Runtime — turn dispatch and streaming
    # ------------------------------------------------------------------

    async def stream(self, agent_id: str, request: dict[str, Any]) -> AsyncIterator[Any]:
        """Stream harness chunks (Langfuse tracing handled inside happyclaw-harness)."""
        if self._harness_manager is None:
            raise self._unavailable_error(agent_id)
        self._require_live_agent(agent_id)

        thread_id = str(request.get("thread_id") or "")
        dispatch_id = await self._dispatch_agent_id(agent_id, thread_id)
        async with (
            self._thread_execution_lock(agent_id, thread_id),
            self._track_invocation(agent_id),
        ):
            self._apply_pending_bootstrap_graph_refresh(dispatch_id)
            req = self._prepare_stream_request(agent_id, request)
            with (
                hitl_thread_scope(thread_id_from_request(req)),
                turn_model_scope(self._stream_model_label(agent_id, req, thread_id)),
            ):
                try:
                    async for chunk in self._harness_manager.stream(dispatch_id, cast(Any, req)):
                        yield chunk
                finally:
                    await self._finalize_session_workspace(agent_id, thread_id)
            self._apply_pending_bootstrap_graph_refresh(dispatch_id)

    async def call(self, agent_id: str, request: dict[str, Any]) -> dict[str, Any]:
        """Non-streaming harness invocation (one-shot agent call)."""
        if self._harness_manager is None:
            raise self._unavailable_error(agent_id)
        self._require_live_agent(agent_id)
        dispatch_id = await self._dispatch_agent_id(agent_id, str(request.get("thread_id") or ""))
        async with self._track_invocation(agent_id):
            self._apply_pending_bootstrap_graph_refresh(dispatch_id)
            req = self._prepare_stream_request(agent_id, request)
            thread_id = str(req.get("thread_id") or thread_id_from_request(req) or "")
            with (
                hitl_thread_scope(thread_id_from_request(req)),
                turn_model_scope(self._stream_model_label(agent_id, req, thread_id)),
            ):
                try:
                    result = await self._harness_manager.call(dispatch_id, cast(Any, req))
                finally:
                    await self._finalize_session_workspace(agent_id, thread_id)
            self._apply_pending_bootstrap_graph_refresh(dispatch_id)
        if not isinstance(result, dict):
            return {"result": result}
        return result

    async def resume_hitl(
        self,
        agent_id: str,
        thread_id: str,
        decisions: list[dict[str, Any]],
    ) -> AsyncIterator[Any]:
        """Resume a paused HITL interrupt for *thread_id*."""
        if self._harness_manager is None:
            raise self._unavailable_error(agent_id)
        self._require_live_agent(agent_id)
        dispatch_id = await self._dispatch_agent_id(agent_id, thread_id)
        async with (
            self._thread_execution_lock(agent_id, thread_id),
            self._track_invocation(agent_id),
        ):
            self._apply_pending_bootstrap_graph_refresh(dispatch_id)
            with (
                hitl_thread_scope(thread_id),
                turn_model_scope(self._stream_model_label(agent_id, {}, thread_id)),
            ):
                try:
                    async for chunk in self._harness_manager.resume_hitl(
                        dispatch_id, thread_id, decisions
                    ):
                        yield chunk
                finally:
                    await self._finalize_session_workspace(agent_id, thread_id)
            self._apply_pending_bootstrap_graph_refresh(dispatch_id)

    def cancel_stream(self, agent_id: str, thread_id: str) -> None:
        """Signal happyclaw-harness to stop the active stream for *(agent_id, thread_id)*."""
        if self._harness_manager is not None:
            dispatch_id = agent_id
            workspace = self.thread_workspace_path(agent_id, thread_id)
            if workspace is not None:
                dispatch_id = self._workspace_pool.get(agent_id, {}).get(
                    _norm_path(workspace), agent_id
                )
            self._harness_manager.cancel(dispatch_id, thread_id)

    def get_thread_model(self, agent_id: str, thread_id: str) -> str | None:
        if self._harness_manager is None:
            return None
        return self._harness_manager.get_thread_model(agent_id, thread_id)

    def set_thread_model(self, agent_id: str, thread_id: str, model: str) -> None:
        if self._harness_manager is not None:
            self._harness_manager.set_thread_model(agent_id, thread_id, model)

    def clear_thread_model(self, agent_id: str, thread_id: str) -> None:
        if self._harness_manager is not None:
            self._harness_manager.clear_thread_model(agent_id, thread_id)

    def _resolve_configured_fallback_model_ref(self) -> str | None:
        """Return the configured fallback without applying runtime health."""
        name, model_id = self._repos.settings_repo.get_active_model()
        if name and model_id:
            ref = f"{name}/{model_id}"
            if self._providers.is_model_ref_usable(ref):
                return ref
        return self._providers.resolve_first_model_ref()

    def resolve_fallback_model_ref(self) -> str | None:
        """Return the first healthy model for an automatic route."""
        configured = self._resolve_configured_fallback_model_ref()
        if configured and self._model_health.is_routable(configured):
            return configured
        for candidate in self._providers.list_auto_route_candidates(needs_multimodal=False):
            if self._model_health.is_routable(candidate.ref):
                return candidate.ref
        return None

    def is_auto_route_model_available(self, ref: str) -> bool:
        """Return whether a usable model can start an automatic route now."""
        return self._providers.is_model_ref_usable(ref) and self._model_health.is_routable(ref)

    # ------------------------------------------------------------------
    # Connectors & MCP — OAuth refresh and pre-chat tool loading
    # ------------------------------------------------------------------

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

    async def list_subagent_summaries(self, agent_id: str) -> list[dict[str, Any]]:
        """Installed subagents for *agent_id* (delegates to happyclaw-harness catalog)."""
        agent = self.get_agent(agent_id)
        rows = [dict(row) for row in await agent.list_subagent_summaries()]
        await _fill_missing_subagent_colors(agent, rows)
        return rows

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

    # ------------------------------------------------------------------
    # Internal — agent startup & workspace seeding
    # ------------------------------------------------------------------

    async def _complete_create_bootstrap(self, row: AgentRow) -> None:
        """Start harness runtime after create (expert files are already seeded on disk)."""
        try:
            fresh = self._repos.agent_repo.get(row.agent_id)
            if fresh is None:
                return
            agent = await self._start_agent(fresh, init_workspace=True)
            if agent is not None and fresh.template_name:
                reload = getattr(agent, "reload_subagents", None)
                if callable(reload):
                    await asyncio.to_thread(reload)
        except Exception:
            logger.exception("Deferred bootstrap failed for agent %s", row.agent_id)

    def _agent_config_dict(self, row: AgentRow) -> dict[str, Any]:
        cfg = parse_config_json(row.config_json)
        return overlay_skill_package_ids(cfg, row)

    async def _seed_expert_template(self, row: AgentRow, template_name: str) -> None:
        """Copy bundled expert files into the agent workspace before harness start."""
        if self._expert_catalog is None:
            logger.warning(
                "Agent %s: template_name=%r set but no expert_catalog configured; skipping",
                row.agent_id,
                template_name,
            )
            return

        expert = self._expert_catalog.get(template_name)
        if expert is None:
            logger.warning(
                "Agent %s: expert %r not found in catalog; skipping template copy",
                row.agent_id,
                template_name,
            )
            return

        from happyclaw.infra.agents.experts.catalog import (  # noqa: PLC0415
            MANIFEST_FILENAME,
            seed_expert_directory,
        )

        expert_dir = self._expert_catalog.expert_dir(template_name)
        if not expert.files and not (expert_dir / MANIFEST_FILENAME).is_file():
            return

        if self._spec_is_opensandbox(self._backend_spec_for_row(row)):
            if self._harness_manager is None:
                logger.info(
                    "Agent %s: skip expert template seed until runtime (ephemeral OpenSandbox)",
                    row.agent_id,
                )
                return
            try:
                workspace = self._harness_manager.get_agent(row.agent_id).agent.workspace
            except KeyError:
                logger.info(
                    "Agent %s: skip expert template seed until runtime (ephemeral OpenSandbox)",
                    row.agent_id,
                )
                return
        else:
            workspace = self._backend_workspace_for_row(row)
        try:
            count = await seed_expert_directory(
                expert_dir=expert_dir,
                workspace=workspace,
                seed_paths=expert.files,
            )
        except Exception as exc:
            logger.warning(
                "Agent %s: expert template %r seed failed: %s",
                row.agent_id,
                template_name,
                exc,
            )
            return
        logger.info(
            "Agent %s: seeded expert template %r (%d files)",
            row.agent_id,
            template_name,
            count,
        )

    # ------------------------------------------------------------------
    # Internal — harness config assembly & stream request prep
    # ------------------------------------------------------------------

    def _agent_runtime_bundle(
        self, row: AgentRow
    ) -> tuple[HarnessAgentConfig, dict[str, Any], list[str], str]:
        from happyclaw.infra.utils.browser_media import (  # noqa: PLC0415
            agent_outbound_screenshots_dir,
            configure_browser_profiles_dir,
            configure_browser_screenshots_dir,
            happyclaw_browser_profiles_dir,
        )

        configure_browser_screenshots_dir(
            agent_outbound_screenshots_dir(self.resolve_workspace_dir(row.agent_id)),
        )
        # Shared across agents — not under a single agent workspace.
        configure_browser_profiles_dir(happyclaw_browser_profiles_dir(self._paths))
        user_display = "User"
        if row.user_id is not None:
            owner = self._repos.user_repo.get(row.user_id)
            if owner is not None:
                user_display = owner.display_name or owner.username or user_display
        cfg = self._build_harness_config(row)
        metadata: dict[str, Any] = {
            "user_id": row.user_id,
            "description": row.description,
            "display_name": row.name,
            "icon": row.icon,
            "template_name": row.template_name,
        }
        self._apply_peer_profile_metadata(metadata, row.agent_id, row.description)
        tags: list[str] = []
        if getattr(row, "kind", None) == "team":
            tags.append("team")
        if row.template_name:
            tags.append(row.template_name)
        return cfg, metadata, tags, user_display

    def _refresh_peer_entry(self, entry: AgentEntry) -> None:
        """Re-read description / guidance cards into a running registry entry."""
        row = self._repos.agent_repo.get(entry.agent_id)
        row_desc = row.description if row is not None else None
        if row is not None and str(row.name or "").strip():
            entry.metadata["display_name"] = row.name
        self._apply_peer_profile_metadata(entry.metadata, entry.agent_id, row_desc)

    def _apply_peer_profile_metadata(
        self,
        metadata: dict[str, Any],
        agent_id: str,
        row_description: str | None,
    ) -> None:
        extra = self._peer_manifest_metadata(agent_id, row_description)
        if row_description and str(row_description).strip():
            metadata["description"] = row_description
        elif extra.get("description"):
            metadata["description"] = extra["description"]
        if "quick_prompts" not in extra:
            return
        prompts = extra["quick_prompts"]
        if isinstance(prompts, list) and prompts:
            metadata["quick_prompts"] = prompts
        else:
            metadata.pop("quick_prompts", None)

    def _peer_manifest_metadata(
        self,
        agent_id: str,
        row_description: str | None,
    ) -> dict[str, Any]:
        """Guidance cards (and fallback description) from workspace ``manifest.json``."""
        extra: dict[str, Any] = {}
        try:
            host = self.resolve_workspace_dir(agent_id, persist_if_missing=False)
        except Exception:
            return extra
        for rel in (Path(".octop") / "manifest.json", Path("manifest.json")):
            path = host / rel
            if not path.is_file():
                continue
            try:
                data = json.loads(path.read_text(encoding="utf-8"))
            except (OSError, json.JSONDecodeError, TypeError, ValueError):
                break
            if not isinstance(data, dict):
                break
            prompts = data.get("quick_prompts")
            extra["quick_prompts"] = prompts if isinstance(prompts, list) else []
            if not (row_description or "").strip():
                desc = data.get("description")
                if isinstance(desc, str | dict) and desc:
                    extra["description"] = desc
            break
        return extra

    def _connector_uid_for(
        self,
        row: AgentRow,
        *,
        connector_user_id: int | None = None,
    ) -> int | None:
        override = self._connector_user_override.get(row.agent_id)
        if override is not None:
            return override
        if connector_user_id is not None:
            return connector_user_id
        return row.user_id

    def _prepare_stream_request(self, agent_id: str, request: dict[str, Any]) -> dict[str, Any]:
        from happyclaw_harness.plugins import collect_plugin_tool_configs  # noqa: PLC0415

        req = dict(request)
        if req.get("agent_id") is None:
            req["agent_id"] = agent_id
        agent_cfg = self.get_config(agent_id)
        plugins_cfg = agent_cfg.get("plugins")
        tool_configs = collect_plugin_tool_configs(
            plugins_cfg if isinstance(plugins_cfg, dict) else None
        )
        if tool_configs:
            configurable = dict(req.get("configurable") or {})
            configurable["plugin_tool_configs"] = tool_configs
            req["configurable"] = configurable
        req = apply_agent_runtime_to_stream_request(req, agent_cfg)
        if dsh_skills_prompts_enabled():
            req = self._apply_dsh_skill_delta(agent_id, req)
        return req

    def _apply_dsh_skill_delta(self, agent_id: str, req: dict[str, Any]) -> dict[str, Any]:
        """Attach this turn's incremental DSH skill text, if the set changed.

        Pure bookkeeping over the per-agent snapshot cached at graph build time:
        no filesystem read happens per turn.
        """

        thread_id = str(req.get("thread_id") or "")
        text = self._dsh().advance_prompt(agent_id, thread_id)
        if not text:
            return req
        configurable = dict(req.get("configurable") or {})
        configurable["dsh_skills_delta"] = text
        req["configurable"] = configurable
        return req

    def _stream_model_label(self, agent_id: str, request: dict[str, Any], thread_id: str) -> str:
        raw = request.get("model")
        if isinstance(raw, str) and raw.strip():
            return raw.strip()
        cfg = request.get("configurable")
        if isinstance(cfg, dict):
            nested = cfg.get("model")
            if isinstance(nested, str) and nested.strip():
                return nested.strip()
        if thread_id:
            with suppress(Exception):
                override = self.get_thread_model(agent_id, thread_id)
                if override:
                    return override
        with suppress(Exception):
            row = self.get_row(agent_id)
            if row is not None and (row.default_model or "").strip():
                return str(row.default_model).strip()
        return ""

    def _install_team_host_dispatch(self) -> None:
        """Team hosts always enqueue inbox work, even on harness 1.0.8 (default sync)."""
        from happyclaw.infra.agents.teams import is_team_agent
        from happyclaw.infra.agents.teams.team_manager import wire_host_dispatch

        team = getattr(self._harness_manager, "team", None)
        if team is None:
            return
        proc = self._team_processor
        room = getattr(proc, "teams", proc)
        installer = getattr(room, "install_host_dispatch", None)
        if callable(installer):
            installer(team)
            return
        wire_host_dispatch(
            team,
            is_team=lambda agent_id: is_team_agent(self.get_row(agent_id)),
            stream_peer=getattr(room, "stream_peer_to_room", None)
            or getattr(proc, "stream_team_peer_to_room", None),
            stream_host=getattr(room, "stream_host_followup_to_room", None),
            take_prompt=getattr(room, "take_peer_prompt", None)
            or getattr(proc, "take_team_peer_prompt", None),
        )

    def _agently_write_interrupts(self, user_id: int | None) -> dict[str, Any]:
        from happyclaw.infra.connectors.gateway.adapters.agently_cli import write_interrupt_on

        if user_id is None:
            return {}
        if not self._repos.connector_repo.connector_feature_allows(user_id):
            return {}
        return write_interrupt_on(
            [
                inst.mcp_server_name
                for inst in self._repos.connector_repo.list_visible(user_id)
                if inst.kind == "agently-cli" and inst.status == "active"
            ]
        )

    def _merge_agently_write_interrupts(
        self, cfg: HarnessAgentConfig, user_id: int | None
    ) -> HarnessAgentConfig:
        extra = self._agently_write_interrupts(user_id)
        if not extra:
            return cfg
        return replace(cfg, interrupt_on={**(cfg.interrupt_on or {}), **extra})

    def _apply_team_host_config(self, cfg: HarnessAgentConfig, row: Any) -> HarnessAgentConfig:
        from happyclaw.infra.agents.teams import host_system_prompt, host_tools_disabled, is_team_agent

        if not is_team_agent(row):
            if "peer_invoke_mode" in _HARNESS_AGENT_CONFIG_FIELDS:
                return replace(cfg, peer_invoke_mode="sync")
            return cfg
        updates: dict[str, Any] = {}
        if "tools_disabled" in _HARNESS_AGENT_CONFIG_FIELDS:
            updates["tools_disabled"] = host_tools_disabled(
                frozenset(getattr(cfg, "tools_disabled", ()) or ())
            )
        if "team_peers" in _HARNESS_AGENT_CONFIG_FIELDS:
            updates["team_peers"] = tuple(self._teams.member_ids(row.agent_id))
        if "peer_invoke_mode" in _HARNESS_AGENT_CONFIG_FIELDS:
            updates["peer_invoke_mode"] = "async"
        if "mcp_server_configs" in _HARNESS_AGENT_CONFIG_FIELDS:
            updates["mcp_server_configs"] = {}
        if "skills_dir" in _HARNESS_AGENT_CONFIG_FIELDS:
            updates["skills_dir"] = None
        if "tools" in _HARNESS_AGENT_CONFIG_FIELDS:
            updates["tools"] = None
        if "subagents_auto_load" in _HARNESS_AGENT_CONFIG_FIELDS:
            updates["subagents_auto_load"] = False
        if "bootstrap_enabled" in _HARNESS_AGENT_CONFIG_FIELDS:
            updates["bootstrap_enabled"] = False
        if "system_prompt" in _HARNESS_AGENT_CONFIG_FIELDS:
            updates["system_prompt"] = host_system_prompt(row, self._repos.user_repo)
        return replace(cfg, **updates) if updates else cfg
