"""Agent lifecycle — start / stop and post-registration runtime seeding.

Split out of :mod:`happyclaw.infra.agents.manager` so AgentManager keeps row/config
reads and runtime streaming. Cross-mixin calls are declared as stubs on
:class:`AgentManagerBase` and resolved through the MRO.
"""

from __future__ import annotations

import asyncio
import logging
import os
from typing import TYPE_CHECKING, Any

from happyclaw.i18n.domains.agents import format_agent_start_error
from happyclaw.infra.agents.manager_base import AgentManagerBase
from happyclaw.infra.agents.plugins.mcp_bind import clamp_bound_mcp_tool_names
from happyclaw.infra.backend.resolver import windows_neutralize_host_root
from happyclaw.infra.connectors.builder import inject_missing_gateway_tools
from happyclaw.infra.errors import ErrorCode, HappyClawError

if TYPE_CHECKING:
    from happyclaw_harness import HarnessAgent, HarnessAgentConfig

    from happyclaw.infra.db.repos.agents import AgentRow

logger = logging.getLogger(__name__)


def _sanitize_bound_mcp_tools(agent: Any) -> None:
    clamp_bound_mcp_tool_names(agent)


class AgentLifecycleMixin(AgentManagerBase):
    """Load agents into the harness registry and unload them again."""

    async def start(self, agent_id: str) -> None:
        """Load agent into harness runtime (no-op config merge)."""
        async with self._lock:
            row = self._repos.agent_repo.get(agent_id)
            if row is None:
                raise HappyClawError(ErrorCode.AGENT_NOT_FOUND, f"agent {agent_id!r} not found")
            await self._start_agent(row, init_workspace=False)

    def _lifecycle_lock_for(self, agent_id: str) -> asyncio.Lock:
        lock = self._agent_lifecycle_locks.get(agent_id)
        if lock is None:
            lock = asyncio.Lock()
            self._agent_lifecycle_locks[agent_id] = lock
        return lock

    @staticmethod
    def _is_already_registered_error(exc: BaseException) -> bool:
        return "already exists in the registry" in str(exc)

    def _happyclaw_harness_or_none(self, agent_id: str) -> HarnessAgent | None:
        if self._harness_manager is None:
            return None
        try:
            return self._harness_manager.get_agent(agent_id).agent
        except KeyError:
            return None

    async def stop(self, agent_id: str) -> None:
        """Unload agent from harness runtime and persist ``last_state=stopped``."""
        async with self._lock:
            row = self._repos.agent_repo.get(agent_id)
            if row is None:
                raise HappyClawError(ErrorCode.AGENT_NOT_FOUND, f"agent {agent_id!r} not found")
            async with self._lifecycle_lock_for(agent_id):
                await asyncio.to_thread(self._quiesce_happyclaw_memory, agent_id)
                await self._release_pool_for_agent(agent_id)
                await self._harness_manager.aremove_agent(agent_id)  # type: ignore[union-attr]
                self._bootstrap_known.pop(agent_id, None)
                # Agent stopped: drop every DSH session cursor and its snapshot.
                self._dsh().discard_agent(agent_id)
                self._repos.agent_repo.set_state(agent_id, "stopped", error=None)

    def _repair_persisted_backend_root(self, row: AgentRow) -> None:
        """Persist a workspace-scoped backend root for agents stored on the wrong drive.

        Older builds wrote the *home drive* (``C:/``) into the default expert's
        ``config.backend.root_dir`` even when ``HAPPYCLAW_HOME`` lived on another
        drive. Resolving already neutralizes that in memory; rewriting the stored
        value keeps the settings UI honest and stops the warning from repeating.
        The original value is logged first.
        """
        if os.name != "nt":
            return
        cfg = self._agent_config_dict(row)
        backend = cfg.get("backend")
        if not isinstance(backend, dict):
            return
        workspace_dir = self.resolve_workspace_dir(row.agent_id)
        fixed = windows_neutralize_host_root(
            backend, workspace_dir=workspace_dir, agent_id=row.agent_id
        )
        if not isinstance(fixed, dict) or fixed == backend:
            return
        cfg["backend"] = fixed
        self.persist_harness_config(row.agent_id, cfg)

    async def _start_agent(
        self, row: AgentRow, *, init_workspace: bool = True
    ) -> HarnessAgent | None:
        assert self._harness_manager is not None, "_start_agent called before boot()"
        self._repair_persisted_backend_root(row)
        if self._harness_manager.shared_factory is None:
            # Single-user mode: no model configured yet is a normal first-run
            # state, not an internal failure. Keep the expert reloadable by the
            # existing "needs model reload" path.
            self._repos.agent_repo.set_state(row.agent_id, "created", error=None)
            logger.info(
                "agent %s not started: no model configured (single-user first run)",
                row.agent_id,
            )
            return None
        async with self._lifecycle_lock_for(row.agent_id):
            existing = self._happyclaw_harness_or_none(row.agent_id)
            if existing is not None:
                # Idempotent: a concurrent reload/boot may have already registered.
                self._repos.agent_repo.set_state(row.agent_id, "running", error=None)
                logger.info(
                    "Agent %s (%s) already in harness registry — skip create",
                    row.agent_id,
                    row.name,
                )
                return existing
            self._bootstrap_known.pop(row.agent_id, None)
            try:
                from happyclaw.infra.agents.teams import is_team_agent  # noqa: PLC0415

                cfg, metadata, tags, user_display = self._agent_runtime_bundle(row)
                # Team hosts already have AGENTS/SOUL/MEMORY from seed_team_template.
                # Never let harness copy builtin skills just to strip them later.
                seed_workspace = init_workspace and not is_team_agent(row)
                from happyclaw.infra.utils import startup_timing as _timing  # noqa: PLC0415

                with _timing.segment("agent.create", agent_id=row.agent_id):
                    entry = await self._harness_manager.acreate_agent(
                        cfg,
                        agent_id=row.agent_id,
                        metadata=metadata,
                        tags=tags,
                        init_workspace=seed_workspace,
                    )
                with _timing.segment("agent.post_start", agent_id=row.agent_id):
                    await self._post_start_agent(row, entry.agent, cfg, user_display=user_display)
                self._repos.agent_repo.set_state(row.agent_id, "running", error=None)
                logger.info("Agent %s (%s) started", row.agent_id, row.name)
                return entry.agent
            except Exception as exc:
                recovered = self._happyclaw_harness_or_none(row.agent_id)
                if recovered is not None and self._is_already_registered_error(exc):
                    self._repos.agent_repo.set_state(row.agent_id, "running", error=None)
                    logger.warning(
                        "Agent %s create raced with another loader; using existing registry entry",
                        row.agent_id,
                    )
                    return recovered
                logger.exception("Failed to start agent %s", row.agent_id)
                self._repos.agent_repo.set_state(
                    row.agent_id,
                    "failed",
                    error=format_agent_start_error(exc),
                )
                return None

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
        from happyclaw.infra.agents.teams import is_team_agent  # noqa: PLC0415

        if is_team_agent(row):
            tags.append("team")
        if row.template_name:
            tags.append(row.template_name)
        return cfg, metadata, tags, user_display

    async def _post_start_agent(
        self,
        row: AgentRow,
        agent: HarnessAgent,
        cfg: HarnessAgentConfig,
        *,
        user_display: str = "User",
    ) -> None:
        from happyclaw.infra.agents.teams import is_team_agent  # noqa: PLC0415

        team_host = is_team_agent(row)
        uid = self._connector_uid_for(row)
        if uid is not None and not team_host:
            inject_missing_gateway_tools(
                agent,
                svc=self._connector_svc,
                connector_repo=self._repos.connector_repo,
                user_id=uid,
                agent_id=row.agent_id,
                mcp_server_configs=cfg.mcp_server_configs,
            )
        if not team_host:
            _sanitize_bound_mcp_tools(agent)
        if team_host:
            self.strip_team_host_runtime_tools(row.agent_id)
        tool_set: frozenset[str] = getattr(agent, "_mcp_tool_name_set", frozenset())
        logger.info(
            "Agent %s started with mcp_servers=%s mcp_tool_count=%d tools_sample=%s",
            row.agent_id,
            sorted(agent.config.mcp_server_configs.keys()),
            len(tool_set),
            sorted(tool_set)[:8],
        )
        if not team_host:
            ws = agent.workspace
            try:
                from happyclaw.infra.agents.builtin_skills import (  # noqa: PLC0415
                    sync_happyclaw_builtin_skills,
                )

                synced_skills = await sync_happyclaw_builtin_skills(ws)
                logger.info(
                    "Agent %s: synced HappyClaw built-in skills=%s",
                    row.agent_id,
                    synced_skills,
                )
            except Exception:
                logger.warning(
                    "Agent %s: failed to sync HappyClaw built-in skills",
                    row.agent_id,
                    exc_info=True,
                )
            if self._plugin_manager is not None:
                agent_plugins = self.get_config(row.agent_id).get("plugins")
                await asyncio.to_thread(
                    self._plugin_manager.sync_skills_to_workspace,
                    ws,
                    agent_plugins=agent_plugins,
                )

        # Patch config when bootstrap finishes, but defer graph recompile until
        # the in-flight turn has fully drained (sync _init_graph mid-stream segfaults).
        if not team_host and not agent.is_bootstrapped():
            agent_id = row.agent_id

            def _on_bootstrap_complete() -> None:
                self._bootstrap_known[agent_id] = True
                self._mark_bootstrap_graph_refresh_pending(agent_id, agent)

            agent.on_bootstrap_complete = _on_bootstrap_complete

    def _mark_bootstrap_graph_refresh_pending(self, agent_id: str, agent: HarnessAgent) -> None:
        """Record DB-backed config updates; graph rebuild runs on the next turn."""
        row = self._repos.agent_repo.get(agent_id)
        if row is None:
            return
        agent._config.system_prompt = row.system_prompt
        if agent._config.memory == ():
            agent._config.memory = None
        self._bootstrap_graph_refresh_pending.add(agent_id)
        logger.info(
            "Bootstrap complete for agent %s — graph refresh deferred to next turn",
            agent_id,
        )

    def _apply_pending_bootstrap_graph_refresh(self, agent_id: str) -> None:
        """Recompile harness graph after bootstrap once no stream is in progress."""
        if agent_id not in self._bootstrap_graph_refresh_pending:
            return
        if self._harness_manager is None:
            return
        try:
            entry = self._harness_manager.get_agent(agent_id)
        except KeyError:
            return
        self._bootstrap_graph_refresh_pending.discard(agent_id)
        try:
            entry.agent._init_graph()
            logger.info("Bootstrap graph refresh applied for agent %s", agent_id)
        except Exception:
            logger.exception("Bootstrap graph refresh failed for agent %s", agent_id)
            self._bootstrap_graph_refresh_pending.add(agent_id)


__all__ = ["AgentLifecycleMixin"]
