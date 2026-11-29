"""Lazy runtime for the Python sidecar.

The sidecar is the only place the agent brain runs once the Rust host owns HTTP,
WebSocket, auth and storage. Boot is deliberately deferred and asynchronous:
the process answers the handshake first so the host's 30 s readiness budget is
never spent on harness graph compilation.
"""

from __future__ import annotations

import asyncio
import logging
from collections.abc import AsyncIterator
from pathlib import Path
from typing import TYPE_CHECKING, Any

if TYPE_CHECKING:
    from happyclaw.infra.agents.manager import AgentManager
    from happyclaw.infra.db.services import SharedServices

logger = logging.getLogger(__name__)

#: Source label recorded on every harness request coming from the Rust host.
SIDECAR_SOURCE = "sidecar"


class SidecarRuntime:
    """Open the control plane, wire the agent manager, and expose turn I/O."""

    def __init__(self, home: Path | None = None) -> None:
        self._home = home
        self._services: SharedServices | None = None
        self._registry: AgentManager | None = None
        self._owner_id: int = 0
        self._locale: str = "zh"
        self._ready: asyncio.Event = asyncio.Event()
        self._boot_error: BaseException | None = None

    # ------------------------------------------------------------------
    # Lifecycle
    # ------------------------------------------------------------------

    async def boot(self) -> None:
        """Open DB/services and start the persisted agents. Idempotent per call."""
        try:
            from happyclaw.config import load_config
            from happyclaw.infra.agents.manager import AgentManager
            from happyclaw.infra.agents.plugins.manager import PluginManager
            from happyclaw.infra.db.factory import open_database
            from happyclaw.infra.db.migrate import run_migrations
            from happyclaw.infra.db.services import build_shared_services
            from happyclaw.infra.users.owner import OwnerIdentityService
            from happyclaw.infra.utils.env_file import apply_env_file, env_file_path
            from happyclaw.infra.utils.paths import PathLayout

            paths = PathLayout(self._home) if self._home is not None else PathLayout.from_env()
            apply_env_file(env_file_path(paths.root))
            config = load_config(paths.config)
            db = open_database(config, paths)
            await asyncio.to_thread(run_migrations, db)
            services = build_shared_services(db=db, paths=paths, config=config)

            plugin_manager = PluginManager(
                plugins_dir=paths.plugins_dir,
                config_path=paths.config,
            )
            await asyncio.to_thread(plugin_manager.seed_bundled)
            await asyncio.to_thread(plugin_manager.load_installed, install_deps=False)

            registry = AgentManager(
                repos=services.repos,
                paths=paths,
                config=config,
                plugin_manager=plugin_manager,
            )
            await registry.boot(restore_agents=False)

            self._services = services
            self._registry = registry
            self._owner_id = await asyncio.to_thread(OwnerIdentityService(services).owner_id)
            self._locale = await asyncio.to_thread(self._resolve_locale)
        except BaseException as exc:  # noqa: BLE001 - surfaced to every waiting turn
            self._boot_error = exc
            logger.exception("sidecar runtime boot failed")
            raise
        finally:
            self._ready.set()

        # Agents compile their graphs here; failures keep the process alive so a
        # single broken expert cannot take the whole host down.
        await registry.restore_agents()

    async def wait_ready(self) -> None:
        """Block until the boot attempt finished, then re-raise its failure."""
        await self._ready.wait()
        if self._boot_error is not None:
            raise self._boot_error

    async def close(self) -> None:
        if self._registry is not None:
            await self._registry.shutdown()
        if self._services is not None:
            self._services.db.close()

    # ------------------------------------------------------------------
    # Turn I/O
    # ------------------------------------------------------------------

    @property
    def locale(self) -> str:
        return self._locale

    def _resolve_locale(self) -> str:
        assert self._services is not None
        try:
            row = self._services.user_repo.get(self._owner_id)
        except Exception:  # noqa: BLE001 - locale is cosmetic
            return "zh"
        locale = getattr(row, "locale", "") if row is not None else ""
        return locale if locale in ("zh", "en") else "zh"

    def turn_request(
        self, agent_id: str, thread_id: str, text: str, model: str | None
    ) -> dict[str, Any]:
        """Build the harness request for one turn.

        ``conversation`` from the host is intentionally ignored: the host is the
        history source of truth for *display*, while the harness owns LangGraph
        checkpoints per ``thread_id``. Replaying host history would double every
        message and fork the checkpoint.
        """
        from happyclaw.infra.gateway.process.harness_request import build_harness_request

        return build_harness_request(
            thread_id=thread_id,
            user_id=self._owner_id,
            source=SIDECAR_SOURCE,
            text=text,
            agent_id=agent_id,
            model=model,
        )

    async def ensure_agent(self, agent_id: str) -> None:
        """Start a newly created agent before its first turn.

        The host owns agent CRUD, so an agent can appear in the shared database
        while this process is already running. ``restore_agents`` is the public
        entry point for starting persisted agents; it skips anything the user
        explicitly stopped, which keeps that intent intact.
        """
        from happyclaw.infra.errors import HappyClawError

        assert self._registry is not None
        try:
            self._registry.get_agent(agent_id)
        except HappyClawError:
            logger.info("agent %s not running yet; restoring agent pool", agent_id)
            await self._registry.restore_agents()

    async def stream(self, agent_id: str, request: dict[str, Any]) -> AsyncIterator[dict[str, Any]]:
        assert self._registry is not None
        await self.ensure_agent(agent_id)
        async for chunk in self._registry.stream(agent_id, request):
            if isinstance(chunk, dict):
                yield chunk

    async def resume(
        self,
        agent_id: str,
        thread_id: str,
        decisions: list[dict[str, Any]],
    ) -> AsyncIterator[dict[str, Any]]:
        assert self._registry is not None
        await self.ensure_agent(agent_id)
        async for chunk in self._registry.resume_hitl(agent_id, thread_id, decisions):
            if isinstance(chunk, dict):
                yield chunk

    def cancel(self, agent_id: str, thread_id: str) -> None:
        if self._registry is None:
            return
        self._registry.cancel_stream(agent_id, thread_id)
