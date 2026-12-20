"""HappyClawServer — process-level orchestrator."""

from __future__ import annotations

import asyncio
import logging
import threading
import uuid
from dataclasses import dataclass
from logging.handlers import TimedRotatingFileHandler as TimedRotatingFileHandler
from pathlib import Path
from typing import TYPE_CHECKING, Any

from happyclaw.config import HappyClawConfig, load_config
from happyclaw.infra.server_boot import ServerBootMixin
from happyclaw.infra.server_boot import _install_process_patches as _install_process_patches
from happyclaw.infra.server_boot_deferred import ServerDeferredMixin
from happyclaw.infra.server_logging import (
    _LEGACY_ROTATED_LOG as _LEGACY_ROTATED_LOG,
)
from happyclaw.infra.server_logging import (
    _ROTATED_LOG_NAME as _ROTATED_LOG_NAME,
)
from happyclaw.infra.server_logging import (
    DEFAULT_LOG_MAX_BYTES as DEFAULT_LOG_MAX_BYTES,
)
from happyclaw.infra.server_logging import (
    DEFAULT_LOG_RETENTION_DAYS as DEFAULT_LOG_RETENTION_DAYS,
)
from happyclaw.infra.server_logging import (
    SizeTimedRotatingFileHandler as SizeTimedRotatingFileHandler,
)
from happyclaw.infra.server_logging import (
    _attach_log_handler as _attach_log_handler,
)
from happyclaw.infra.server_logging import (
    _build_log_handler as _build_log_handler,
)
from happyclaw.infra.server_logging import (
    _dated_log_namer as _dated_log_namer,
)
from happyclaw.infra.server_logging import (
    _HappyClawLogFormatter as _HappyClawLogFormatter,
)
from happyclaw.infra.server_logging import (
    _iter_rotated_logs as _iter_rotated_logs,
)
from happyclaw.infra.server_logging import (
    _migrate_legacy_rotated_logs as _migrate_legacy_rotated_logs,
)
from happyclaw.infra.server_logging import (
    _parse_log_compress as _parse_log_compress,
)
from happyclaw.infra.server_logging import (
    _parse_log_max_bytes as _parse_log_max_bytes,
)
from happyclaw.infra.server_logging import (
    _parse_log_retention_days as _parse_log_retention_days,
)
from happyclaw.infra.server_logging import (
    _purge_stale_logs as _purge_stale_logs,
)
from happyclaw.infra.server_logging import (
    delaycompress_rotated_logs as delaycompress_rotated_logs,
)
from happyclaw.infra.server_logging import (
    gzip_rotated_log as gzip_rotated_log,
)
from happyclaw.infra.setup.wizard_tokens import WizardTokenStore
from happyclaw.infra.utils.paths import PathLayout
from happyclaw.infra.utils.process_resources import ensure_nofile_limit

# Everything below is imported lazily inside the boot phases. Importing the agent
# stack (happyclaw_harness → deepagents → langchain, plus the expert catalogs and the
# scheduler) at module scope costs tens of seconds on slow volumes, and it all
# happens again from scratch during ``start_runtime()`` — which runs *after* the
# socket is bound. Keep this module import cheap so the listener comes up early.
if TYPE_CHECKING:
    from happyclaw.infra.agents.experts.catalog import ExpertCatalog
    from happyclaw.infra.agents.manager import AgentManager
    from happyclaw.infra.agents.plugins.manager import PluginManager
    from happyclaw.infra.agents.subagents.catalog import SubagentCatalog
    from happyclaw.infra.auth.ldap.service import LdapAuthService
    from happyclaw.infra.auth.ldap.throttle import LdapBindThrottle
    from happyclaw.infra.auth.sso.service import SsoService
    from happyclaw.infra.cron.manager import CronManager
    from happyclaw.infra.db.services import SharedServices
    from happyclaw.infra.gateway.gateway import Gateway
    from happyclaw.infra.history.trajectory.service import TrajectoryService
    from happyclaw.infra.proactive.scheduler import ProactiveCareScheduler
    from happyclaw.infra.users.manager import UserManager

logger = logging.getLogger(__name__)


@dataclass
class AppRuntime:
    """Live singletons — constructed after boot."""

    agent_registry: AgentManager
    gateway: Gateway
    cron_manager: CronManager
    user_manager: UserManager
    proactive_scheduler: ProactiveCareScheduler
    trajectory_service: TrajectoryService | None = None
    bridge_manager: Any | None = None

    def replace_services(self, services: SharedServices, config: HappyClawConfig) -> None:
        """Retarget all runtime singletons onto a new SharedServices / config.

        Used when the setup wizard hot-swaps the control-plane DB while empty.
        """
        self.user_manager.replace_services(services)
        self.agent_registry.replace_persistence(services.repos, config)
        self.gateway.replace_repos(services.repos)
        self.cron_manager.replace_repos(services.repos)
        self.proactive_scheduler.replace_persistence(
            config_repo=services.repos.proactive_care_config_repo,
            session_repo=services.repos.session_repo,
            care_push_repo=services.repos.care_push_repo,
            thread_repo=services.repos.thread_repo,
        )
        if self.trajectory_service is not None:
            from happyclaw.infra.history.trajectory.store import TrajectoryStore  # noqa: PLC0415

            self.trajectory_service.replace_store(TrajectoryStore(services.trajectory_event_repo))


class _LazyCatalogProxy:
    """Catalog handle that loads the real one on first attribute use.

    ``AgentManager`` only reads the expert catalog when an agent is created
    from a template, so holding this proxy keeps the catalog import and its
    directory scan off both the listen path and the first-turn path.
    """

    __slots__ = ("_server", "_attr")

    def __init__(self, server: HappyClawServer, attr: str) -> None:
        self._server = server
        self._attr = attr

    def __getattr__(self, item: str) -> Any:
        return getattr(getattr(self._server, self._attr), item)


class HappyClawServer(ServerDeferredMixin, ServerBootMixin):
    def __init__(self, home: Path | None = None) -> None:
        self._home = home or PathLayout.from_env().root
        self.paths = PathLayout(self._home)
        self.config: HappyClawConfig | None = None
        self.services: SharedServices | None = None
        self.app_runtime: AppRuntime | None = None
        self._expert_catalog: ExpertCatalog | None = None
        self._subagent_catalog: SubagentCatalog | None = None
        self._catalog_lock = threading.Lock()
        self.plugin_manager: PluginManager | None = None
        self.wizard_tokens = WizardTokenStore(ttl_seconds=300)
        self._started = False
        self._started_at: int | None = None
        self._default_agent_task: asyncio.Task[None] | None = None
        self._agent_restore_task: asyncio.Task[None] | None = None
        self._auto_update_task: asyncio.Task[None] | None = None
        self.instance_id = uuid.uuid4().hex
        self._serve_background = True
        self._sso_service: SsoService | None = None
        self._ldap_service: LdapAuthService | None = None
        self._ldap_bind_throttle: LdapBindThrottle | None = None
        self._ldap_bind_throttle_services: SharedServices | None = None

    # Backward compat: expose user_manager directly
    @property
    def user_manager(self) -> UserManager | None:
        return self.app_runtime.user_manager if self.app_runtime else None

    @property
    def expert_catalog(self) -> ExpertCatalog:
        """Expert catalog, loaded on first use (import + directory scan ~5–11s)."""
        self.ensure_catalogs()
        assert self._expert_catalog is not None
        return self._expert_catalog

    @property
    def subagent_catalog(self) -> SubagentCatalog:
        self.ensure_catalogs()
        assert self._subagent_catalog is not None
        return self._subagent_catalog

    @property
    def expert_catalog_lazy(self) -> Any:
        """Handle for callers that can defer until the first real lookup."""
        return _LazyCatalogProxy(self, "expert_catalog")

    def ensure_catalogs(self) -> None:
        """Load catalogs once; safe to call from the event loop or a thread."""
        if self._expert_catalog is not None and self._subagent_catalog is not None:
            return
        with self._catalog_lock:
            if self._expert_catalog is None or self._subagent_catalog is None:
                self._load_catalogs()

    @property
    def owner_identity(self) -> Any:
        """The single local user for this installation."""
        if self.services is None:
            from happyclaw.infra.errors import ErrorCode, HappyClawError  # noqa: PLC0415

            raise HappyClawError(
                ErrorCode.SINGLE_USER_INIT_FAILED,
                "control-plane database is not available",
                status=503,
            )
        return self.services.owner

    @property
    def sso_service(self) -> SsoService:
        """Process-level SSO service so discovery/JWKS cache survives across requests."""
        from happyclaw.infra.auth.sso.service import SsoService as SsoServiceCls  # noqa: PLC0415

        if self.services is None or self.user_manager is None:
            raise RuntimeError("SSO service requires a started server with user manager")
        if (
            self._sso_service is None
            or getattr(self._sso_service, "_services", None) is not self.services
            or getattr(self._sso_service, "_user_manager", None) is not self.user_manager
        ):
            self._sso_service = SsoServiceCls(self.services, self.user_manager)
        return self._sso_service

    @property
    def ldap_service(self) -> LdapAuthService:
        """Process-level LDAP service, rebound whenever services are swapped."""
        from happyclaw.infra.auth.ldap.service import (
            LdapAuthService as LdapAuthServiceCls,  # noqa: PLC0415
        )

        if self.services is None or self.user_manager is None:
            raise RuntimeError("LDAP service requires a started server with user manager")
        if (
            self._ldap_service is None
            or getattr(self._ldap_service, "_services", None) is not self.services
            or getattr(self._ldap_service, "_user_manager", None) is not self.user_manager
        ):
            self._ldap_service = LdapAuthServiceCls(self.services, self.user_manager)
        return self._ldap_service

    @property
    def ldap_bind_throttle(self) -> LdapBindThrottle:
        """Process-level brute-force backoff for directory binds."""
        from happyclaw.infra.auth.ldap.throttle import (
            LdapBindThrottle as ThrottleCls,  # noqa: PLC0415
        )

        if self.services is None:
            raise RuntimeError("LDAP throttle requires a started server")
        if (
            self._ldap_bind_throttle is None
            or self._ldap_bind_throttle_services is not self.services
        ):
            config = self.services.config
            self._ldap_bind_throttle = ThrottleCls(
                max_attempts=config.login_max_attempts,
                window_seconds=60,
                block_seconds=config.login_lockout_seconds,
            )
            self._ldap_bind_throttle_services = self.services
        return self._ldap_bind_throttle

    @property
    def database_bound(self) -> bool:
        """True once the control-plane DB is open and shared services exist."""
        return self.services is not None

    @property
    def runtime_ready(self) -> bool:
        """True once the agent runtime (gateway/cron/agents) is wired."""
        return self.app_runtime is not None

    async def start(self, *, serve_background: bool = True, boot_runtime: bool = True) -> None:
        """Open the DB and build shared services.

        ``boot_runtime=False`` leaves the agent runtime unwired so the caller can
        bind the HTTP listener first and call :meth:`start_runtime` afterwards
        (``happyclaw run`` does exactly that to keep the splash screen short).
        """
        if self._started:
            return
        import time  # noqa: PLC0415

        from happyclaw.infra.utils import startup_timing as _timing  # noqa: PLC0415

        _timing.mark("start.enter")
        self._serve_background = serve_background
        self.paths.ensure_root()
        # fnOS/容器内非 root 用户场景：把用户级 npm 全局 bin 目录（~/.npm-global）
        # 纳入进程 PATH，保证连接器 CLI（wecom-cli / lark-cli）可被检测与调用。
        _preflight_t0 = time.perf_counter()
        # ``ensure_cli_path`` lives in the connectors package, whose import chain
        # (Feishu/WeCom/DingTalk SDKs → aiohttp) costs seconds. Nothing on the
        # pre-listen path needs it; connector CLIs are only spawned later, so it
        # runs in ``_prepare_runtime`` instead.
        _preflight_cli = time.perf_counter()
        from happyclaw.infra.utils.env_file import apply_env_file, env_file_path  # noqa: PLC0415

        apply_env_file(env_file_path(self.paths.root))
        from happyclaw.infra.utils.proxy_env import ensure_loopback_no_proxy  # noqa: PLC0415

        # Local model servers must never be routed through a system proxy.
        ensure_loopback_no_proxy()
        _preflight_env = time.perf_counter()
        self._setup_logging()
        _preflight_log = time.perf_counter()
        # Split the otherwise opaque "process" segment: these three lines make it
        # obvious whether the pre-listen time is interpreter/imports or preflight.
        _timing.emit("preflight.cli_path", (_preflight_cli - _preflight_t0) * 1000.0)
        _timing.emit("preflight.env_file", (_preflight_env - _preflight_cli) * 1000.0)
        _timing.emit("preflight.logging", (_preflight_log - _preflight_env) * 1000.0)
        _timing.emit(
            "preflight.total",
            (_preflight_log - _preflight_t0) * 1000.0,
            since_start_enter_ms=round(_timing.since_mark_ms("start.enter") or 0.0, 1),
        )
        # Logged only now: the file handler does not exist before _setup_logging().
        _timing.emit_process()
        ensure_nofile_limit()
        # The tool-side process patches (grep fallback, shell output decoding,
        # Google discovery) live in ``happyclaw.infra.backend``, whose package
        # import pulls the harness (deepagents → langchain, ~5s of CPU). Nothing
        # on the pre-listen path needs them — they only matter once an agent tool
        # runs — so they are installed in ``_prepare_runtime`` instead. This
        # keeps the socket bind (and therefore ``/api/health``) seconds earlier.
        with _timing.segment("config"):
            with _timing.segment("config.load"):
                config = load_config(self.paths.config)
            self.config = config

        import time  # noqa: PLC0415

        self._started_at = int(time.time())

        from happyclaw.infra.db.factory import (  # noqa: PLC0415
            open_database,
            should_defer_control_plane_db,
        )

        if should_defer_control_plane_db(config, self.paths):
            # Deprecated: single-user mode always binds the default SQLite DB at
            # boot. The branch stays empty on purpose so a stale config cannot
            # defer the control plane and block /api/health on first launch.
            logger.info("single-user mode: ignoring deferred control-plane setup")

        with _timing.segment("db"):
            from happyclaw.infra.db.migrate import run_migrations  # noqa: PLC0415

            db = open_database(config, self.paths)
            run_migrations(db)
        with _timing.segment("services"):
            from happyclaw.infra.db.services import build_shared_services  # noqa: PLC0415

            self.services = build_shared_services(db=db, paths=self.paths, config=config)
            from happyclaw.infra.auth.captcha import boot_from_services  # noqa: PLC0415

            boot_from_services(self.services.settings_repo, self.services.secret_repo)
            self._ensure_jwt_secret()
            # Resolve (and create when the DB is empty) the one local owner before
            # serving traffic so every request maps to the same identity.
            self.services.owner.ensure()
        self._started = True
        _timing.mark("services.done")
        if boot_runtime:
            await self.start_runtime()

    async def start_runtime(self) -> None:
        """Build catalogs and boot the agent runtime after the socket is bound.

        Split out of :meth:`start` on purpose: this phase imports the agent stack
        (harness, langchain, deepagents) and scans the expert/subagent catalogs,
        which together dominate cold-start time. The HTTP listener is already
        accepting connections while it runs, so ``/api/health`` answers first.
        """
        from happyclaw.infra.utils import startup_timing as _timing  # noqa: PLC0415

        if self.app_runtime is not None:
            return
        config = self.config
        if config is None:
            raise RuntimeError("start_runtime() called before start()")
        if self.services is None:
            raise RuntimeError("start_runtime() called before the database is bound")

        with _timing.segment("runtime.prepare"):
            await asyncio.to_thread(self._prepare_runtime)

        with _timing.segment("runtime"):
            await self._boot_runtime(config)

        assert self.user_manager is not None
        self._emit_wizard_password(user_count=self.user_manager.count())
        self._schedule_default_agent_bootstrap()

    async def bind_control_plane(self) -> None:
        """Open the configured control-plane DB and boot runtime (first-run wizard).

        Idempotent when already bound: no-op. Call after persisting ``database``
        into ``config.json``. Does not rebind an existing live pool — use
        ``rebind_control_plane`` only when swapping while ``user_count == 0``.
        """
        if self.database_bound:
            return
        config = load_config(self.paths.config)
        self.config = config
        from happyclaw.infra.db.factory import open_database  # noqa: PLC0415
        from happyclaw.infra.db.migrate import run_migrations  # noqa: PLC0415
        from happyclaw.infra.db.services import build_shared_services  # noqa: PLC0415

        if self.plugin_manager is None:
            self._load_plugins()
        db = open_database(config, self.paths)
        try:
            run_migrations(db)
        except Exception:
            db.close()
            raise
        self.services = build_shared_services(db=db, paths=self.paths, config=config)
        from happyclaw.infra.auth.captcha import boot_from_services  # noqa: PLC0415

        boot_from_services(self.services.settings_repo, self.services.secret_repo)
        self._ensure_jwt_secret()
        await self._boot_runtime(config)
        logger.info(
            "control-plane database bound driver=%s",
            config.database.driver,
        )
