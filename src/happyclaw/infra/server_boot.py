"""HappyClawServer boot phases — runtime wiring, warmups, and shutdown.

Split out of :mod:`happyclaw.infra.server` so the composition core
(``start`` / ``start_runtime`` / ``bind_control_plane`` and the service
properties) stays in the original module. Cross-mixin state is declared as
contract stubs here and resolved through the MRO against
:class:`~happyclaw.infra.server.HappyClawServer`.
"""

from __future__ import annotations

import asyncio
import logging
import os
import time
from contextlib import suppress
from typing import TYPE_CHECKING, Any, cast

from happyclaw.config import HappyClawConfig
from happyclaw.infra.server_logging import (
    _attach_log_handler,
    _build_log_handler,
    _migrate_legacy_rotated_logs,
    _parse_log_compress,
    _parse_log_max_bytes,
    _parse_log_retention_days,
    _purge_stale_logs,
    delaycompress_rotated_logs,
)

if TYPE_CHECKING:
    from happyclaw.infra.agents.experts.catalog import ExpertCatalog
    from happyclaw.infra.agents.manager import AgentManager
    from happyclaw.infra.agents.plugins.manager import PluginManager
    from happyclaw.infra.agents.subagents.catalog import SubagentCatalog
    from happyclaw.infra.control.device_link.today import TodayCollector
    from happyclaw.infra.db.services import SharedServices
    from happyclaw.infra.server import AppRuntime, HappyClawServer
    from happyclaw.infra.utils_paths import PathLayout

# The lifecycle integration test pins this logger name
# (``caplog.at_level(..., logger="happyclaw.infra.server")``), so records emitted
# from the boot phases must keep the canonical server logger even though the
# code lives in a separate module.
logger = logging.getLogger("happyclaw.infra.server")


def _install_process_patches() -> None:
    """Install the agent-tool process patches (grep, shell output, Google discovery).

    Their package (``happyclaw.infra.backend``) imports the harness, which costs
    seconds of CPU, so this runs from :meth:`HappyClawServer._prepare_runtime`
    after the socket is bound instead of before the listener comes up.
    """
    from happyclaw.infra.backend.grep_safety import install_safe_grep_fallback
    from happyclaw.infra.backend.shell_output import install_shell_output_decoding
    from happyclaw.infra.utils.google_discovery import install_google_discovery_fallback

    install_safe_grep_fallback()
    install_shell_output_decoding()
    # The bundle drops googleapiclient's offline discovery corpus; wrap
    # build() so Google Drive/Gmail tools fall back to the network.
    install_google_discovery_fallback()


class ServerBootMixin:
    """Boot phases, deferred warmups, and shutdown of HappyClawServer."""

    # State owned by HappyClawServer — contract declarations so each method
    # type-checks on its own; the real values are set by ``HappyClawServer.__init__``.
    paths: PathLayout
    config: HappyClawConfig | None
    services: SharedServices | None
    app_runtime: AppRuntime | None
    plugin_manager: PluginManager | None
    instance_id: str
    _started: bool
    _started_at: int | None
    _serve_background: bool
    _default_agent_task: asyncio.Task[None] | None
    _agent_restore_task: asyncio.Task[None] | None
    _auto_update_task: asyncio.Task[None] | None
    _evolution_task: asyncio.Task[None] | None
    evolution_trust_ok: bool
    _expert_catalog: ExpertCatalog | None
    _subagent_catalog: SubagentCatalog | None
    _today_collector: TodayCollector | None

    @property
    def expert_catalog_lazy(self) -> Any:
        """Lazy catalog proxy — real property lives on HappyClawServer."""
        raise NotImplementedError

    def _prepare_runtime(self) -> None:
        """Worker-thread half of :meth:`HappyClawServer.start_runtime`: imports, catalogs, plugins.

        Runs off the event loop so ``/api/health`` keeps answering while the
        agent stack (harness → deepagents → langchain) is being imported.
        """
        # Process-wide tool patches. Importing their package pulls the harness,
        # so they are installed here (after the socket is bound, before the
        # runtime is usable) rather than on the pre-listen path.
        _install_process_patches()

        import happyclaw.infra.agents.manager  # noqa: F401, PLC0415
        import happyclaw.infra.agents.plugins.manager  # noqa: F401, PLC0415
        import happyclaw.infra.agents.providers.store  # noqa: F401, PLC0415
        import happyclaw.infra.agents.subagents.catalog  # noqa: F401, PLC0415
        import happyclaw.infra.cron.manager  # noqa: F401, PLC0415
        import happyclaw.infra.gateway.gateway  # noqa: F401, PLC0415
        import happyclaw.infra.proactive.scheduler  # noqa: F401, PLC0415
        import happyclaw.infra.proactive.service  # noqa: F401, PLC0415
        import happyclaw.infra.users.manager  # noqa: F401, PLC0415
        from happyclaw.infra.connectors.gateway.cli_install import ensure_cli_path  # noqa: PLC0415

        ensure_cli_path()
        self._load_plugins()

    def _run_startup_selfcheck(self) -> None:
        """Run the non-destructive startup self-check and log its Chinese summary.

        Runs in a worker thread from ``_boot_runtime`` so the checks (DB probe,
        directory walk, provider query, disk usage) never block the event loop.
        """
        services = self.services
        if services is None:
            return
        from happyclaw.infra.selfcheck import StartupSelfCheck  # noqa: PLC0415

        report = StartupSelfCheck(
            paths=self.paths,
            db_pool=services.db,
            providers_provider=services.provider_repo,
        ).run()
        logger.info(report.summary)
        for item in report.items:
            if not item.ok:
                logger.warning("启动自检异常项「%s」：%s", item.name, item.detail)
        self._confirm_upgrade_startup(services)

    def _confirm_upgrade_startup(self, services: object) -> None:
        """Reconcile pending upgrade attempts with the version that booted.

        A confirmed attempt records the last good version; two consecutive boots
        that never load the installed target flag a rollback recommendation.
        Never fatal: a broken ledger must not block startup.
        """
        settings = getattr(services, "settings_repo", None)
        try:
            from happyclaw.infra.setup.upgrade_guard import UpgradeGuard  # noqa: PLC0415

            summary = UpgradeGuard(paths=self.paths, settings_repo=settings).confirm_startup()
        except Exception:
            logger.exception("升级台账确认失败（非致命）")
            return
        if summary["confirmed"]:
            logger.info("升级已确认：当前运行 %s", summary["current_version"])
        if summary["rollback_recommended"]:
            logger.warning(
                "升级后连续启动仍未生效（当前 %s），建议在设置中回滚到上一版本",
                summary["current_version"],
            )

    async def _run_auto_update(self) -> None:
        """Periodic upgrade check; auto-install is opt-in via the update policy."""
        services = self.services
        if services is None:
            return
        from happyclaw.infra.desktop import desktop_shell_enabled  # noqa: PLC0415

        if desktop_shell_enabled():
            # The desktop shell owns the runtime and its updates.
            return
        from happyclaw.infra.setup.auto_update import AutoUpdateLoop  # noqa: PLC0415
        from happyclaw.infra.setup.upgrade_guard import UpgradeGuard  # noqa: PLC0415

        guard = UpgradeGuard(paths=self.paths, settings_repo=services.settings_repo)
        loop = AutoUpdateLoop(settings_repo=services.settings_repo, guard=guard)
        await loop.run()

    async def _run_evolution_loop(self) -> None:
        """Resident self-evolution loop: mine signals, then execute one issue."""
        services = self.services
        if services is None:
            return
        from happyclaw.infra.evolution.flags import evolution_enabled  # noqa: PLC0415

        if not evolution_enabled():
            return
        from happyclaw.infra.evolution.loop import (  # noqa: PLC0415
            EvolutionLoop,
            build_runtime,
        )

        runtime = build_runtime(self, agent_id="main")
        loop = EvolutionLoop(
            tick=runtime.tick,
            settings_repo=services.settings_repo,
            first_delay_s=60,
        )
        await loop.run()

    def _verify_evolution_trust(self) -> None:
        """Pin/verify the files self-evolution must never change.

        A mismatch downgrades automatic application to L0; it never blocks boot.
        """
        from happyclaw.infra.evolution.trust_root import pin, verify  # noqa: PLC0415

        try:
            ok, changed = verify(self.paths)
        except Exception:
            self.evolution_trust_ok = False
            logger.exception("自迭代信任根校验异常，已降级为 L0")
            return
        if not ok:
            self.evolution_trust_ok = False
            logger.warning(
                "自迭代信任根已变更，自动应用降级为 L0：%s", ", ".join(changed)
            )
            return
        self.evolution_trust_ok = True
        try:
            from happyclaw.infra.evolution.targets import evolution_root  # noqa: PLC0415

            if not (evolution_root(self.paths) / "trust_root.json").exists():
                pin(self.paths)
        except Exception:
            logger.exception("自迭代信任根写入失败（非致命）")

    async def _deferred_runtime_warmup(self, config: HappyClawConfig) -> None:
        """Filesystem walks and config tweaks that do not gate first paint.

        Runs as a fire-and-forget ``asyncio.create_task`` from ``_boot_runtime``
        so the agent runtime keeps wiring the event loop while these happen.
        Never raises — a failed avatar/snapshot scan must not bring the server
        down.
        """
        if self.services is None:
            return
        from happyclaw.infra.agents.experts.snapshot_store import (  # noqa: PLC0415
            adopt_local_snapshots,
        )
        from happyclaw.infra.users.profile_avatar import adopt_local_avatars  # noqa: PLC0415
        from happyclaw.infra.utils.browser_media import (  # noqa: PLC0415
            configure_browser_idle_timeout,
        )

        try:
            adopt_local_avatars(
                self.services.profile_avatar_repo,
                self.services.settings_repo,
                self.paths,
            )
            adopt_local_snapshots(
                self.services.control_file_repo,
                self.services.settings_repo,
                self.paths.published_experts_dir,
            )
            configure_browser_idle_timeout(config.browser_idle_timeout_minutes)
        except Exception:  # pragma: no cover - best effort only
            logger.exception("deferred runtime warmup failed (non-fatal)")

    def _load_catalogs(self) -> None:
        from happyclaw.infra.utils import startup_timing as _timing  # noqa: PLC0415

        with _timing.segment("catalogs.load"):
            from happyclaw.infra.agents.experts.catalog import (  # noqa: PLC0415
                ExpertCatalog,
                default_library_root,
            )
            from happyclaw.infra.agents.subagents.catalog import (  # noqa: PLC0415
                SubagentCatalog,
                default_package_root,
            )

            expert_catalog = ExpertCatalog(
                default_library_root(),
                extra_roots=[self.paths.expert_market_dir],
            )
            expert_catalog.refresh()
            subagent_catalog = SubagentCatalog(default_package_root())
            subagent_catalog.refresh()
            self._expert_catalog = expert_catalog
            self._subagent_catalog = subagent_catalog

    def _load_plugins(self, *, install_deps: bool = False) -> None:
        """Discover bundled + on-disk plugins.

        ``install_deps`` defaults to ``False`` so cold start never blocks on
        ``pip install``. The per-plugin dependency install is triggered lazily
        only when the user first opens the plugin management page — bundling is
        already complete, so deferring dependencies only affects freshly
        dropped user plugins, not the shipped demo plugins.
        """
        from happyclaw.infra.agents.plugins.manager import PluginManager  # noqa: PLC0415

        self.plugin_manager = PluginManager(
            plugins_dir=self.paths.plugins_dir,
            config_path=self.paths.config,
        )
        self.plugin_manager.seed_bundled()
        self.plugin_manager.load_installed(install_deps=install_deps)
        self._apply_plugin_channels()

    async def _boot_runtime(self, config: HappyClawConfig) -> None:
        assert self.services is not None
        assert self.plugin_manager is not None
        self._verify_evolution_trust()

        # Plugin backend snapshot and the DSH runtime preference both live in
        # settings; load them before any agent graph is built.
        from happyclaw.infra.agents.plugins.backend_scope import (  # noqa: PLC0415
            dsh_runtime_preference,
            load_backend_cache,
        )
        from happyclaw.infra.dsh.compat.switch import set_runtime_override  # noqa: PLC0415

        load_backend_cache(self.services.settings_repo)
        set_runtime_override(dsh_runtime_preference(self.services.settings_repo))

        from happyclaw.infra.utils import startup_timing as _timing  # noqa: PLC0415

        # Imported here, not at module scope: this is the agent stack (harness →
        # deepagents → langchain) and it must stay off the pre-listen path.
        with _timing.segment("runtime.imports"):
            from happyclaw.infra.agents.manager import AgentManager  # noqa: PLC0415
            from happyclaw.infra.agents.providers.store import (  # noqa: PLC0415
                sync_provider_preset_models,
            )
            from happyclaw.infra.cron.manager import CronManager  # noqa: PLC0415
            from happyclaw.infra.gateway.gateway import Gateway  # noqa: PLC0415
            from happyclaw.infra.proactive.scheduler import (  # noqa: PLC0415
                ProactiveCareScheduler,
            )
            from happyclaw.infra.proactive.service import ProactiveCareService  # noqa: PLC0415
            from happyclaw.infra.users.manager import UserManager  # noqa: PLC0415

        with _timing.segment("services.providers"):
            added = await asyncio.get_running_loop().run_in_executor(
                None, sync_provider_preset_models, self.services.provider_repo
            )
        if added:
            logger.info("Added %d newly bundled provider models", added)

        # 启动自检：把数据库、目录、模型凭据与磁盘的检查结论以中文摘要写进日志。
        # 放在监听已绑定之后执行，慢盘或模型查询不会拖住 /api/health；
        # 自检失败只降级为告警，不阻断启动。
        with _timing.segment("services.selfcheck"):
            try:
                await asyncio.to_thread(self._run_startup_selfcheck)
            except Exception:
                logger.exception("启动自检执行失败（非致命）")

        # Deferred past a fast initial scan: avatar/snapshot adoption and
        # browser idle-tuning are pure filesystem/config tweaks and never
        # block the HTTP listener.
        asyncio.create_task(
            self._deferred_runtime_warmup(config),
            name="deferred-runtime-warmup",
        )
        self._auto_update_task = asyncio.create_task(
            self._run_auto_update(),
            name="auto-update",
        )
        self._evolution_task = asyncio.create_task(
            self._run_evolution_loop(),
            name="evolution-loop",
        )

        # attach_control_plane must run after services are bound (DB access), but
        # seed_bundled + load_installed(install_deps=False) already ran in
        # ``_prepare_runtime``; do not repeat the pip-less scan.
        self.plugin_manager.attach_control_plane(
            self.services.control_file_repo,
            self.services.settings_repo,
        )

        registry = AgentManager(
            repos=self.services.repos,
            paths=self.paths,
            config=config,
            expert_catalog=self.expert_catalog_lazy,
            plugin_manager=self.plugin_manager,
        )

        from happyclaw.infra.history.retire_v2 import migrate_history_v2  # noqa: PLC0415

        try:
            with _timing.segment("services.history_migrate"):
                await asyncio.to_thread(migrate_history_v2, self.paths, self.services.db, registry)
        except Exception:
            self.services.db.close()
            self.services = None
            raise

        from happyclaw.infra.history.trajectory.live import TrajectoryLiveBus  # noqa: PLC0415
        from happyclaw.infra.history.trajectory.service import TrajectoryService  # noqa: PLC0415
        from happyclaw.infra.history.trajectory.store import TrajectoryStore  # noqa: PLC0415

        trajectory_service = TrajectoryService(
            TrajectoryStore(self.services.trajectory_event_repo),
            TrajectoryLiveBus(),
        )

        gateway = Gateway(
            agent_manager=registry,
            repos=self.services.repos,
            trajectory_service=trajectory_service,
            instance_id=self.instance_id,
        )
        with _timing.segment("services.gateway_boot"):
            await gateway.boot(serve_background=self._serve_background)

        from happyclaw.infra.bao.followup import BaoFollowupService  # noqa: PLC0415

        # Attached after boot so the turn-completion hook can nudge a stalled
        # task forward or notify the user without a separate polling loop.
        gateway.set_bao_followup(BaoFollowupService(server=self, gateway=gateway))

        from happyclaw import __version__  # noqa: PLC0415

        started_at = self._started_at
        if started_at is None:
            import time  # noqa: PLC0415

            started_at = int(time.time())
        gateway.set_slash_meta(version=__version__, started_at=started_at)
        self._started_at = started_at

        from happyclaw.infra.cron.delivery import CronDeliveryService  # noqa: PLC0415

        cron_delivery = CronDeliveryService(
            gateway=gateway,
            agent_manager=registry,
            repos=self.services.repos,
        )
        cron_mgr = CronManager(
            gateway=gateway,
            delivery_service=cron_delivery,
            repos=self.services.repos,
            timezone=config.default_timezone,
            instance_id=self.instance_id,
        )
        with _timing.segment("services.cron"):
            await cron_mgr.boot(serve_background=self._serve_background)

        if self._serve_background:
            from happyclaw.infra.setup.tls.renewal import install_auto_renewal_job

            install_auto_renewal_job(cron_mgr, paths=self.paths)

            from happyclaw.infra.backup.auto import install_auto_backup_job

            # The runtime instance is always a full HappyClawServer; the mixin
            # only narrows the static view of ``self``.
            install_auto_backup_job(cron_mgr, server=cast("HappyClawServer", self))

        registry.set_cron_manager(cron_mgr)
        registry.set_team_processor(gateway.processor.teams)
        hitl_session_store = gateway.processor.hitl_coordinator.session_policies
        hitl_session_store.replace_repo(self.services.repos.thread_repo)
        registry.set_hitl_session_store(hitl_session_store)

        care_service = ProactiveCareService(
            gateway=gateway,
            care_push_repo=self.services.repos.care_push_repo,
            agent_manager=registry,
            timezone=config.default_timezone,
        )
        proactive_scheduler = ProactiveCareScheduler(
            care_service=care_service,
            config_repo=self.services.repos.proactive_care_config_repo,
            session_repo=self.services.repos.session_repo,
            agent_repo=self.services.repos.agent_repo,
            user_repo=self.services.repos.user_repo,
            thread_repo=self.services.repos.thread_repo,
            care_push_repo=self.services.repos.care_push_repo,
            is_agent_busy=registry.is_agent_active,
            default_timezone=config.default_timezone,
        )
        registry.set_proactive_scheduler(proactive_scheduler)

        # 手机侧信息整合（Today）：周期采集 + 事件触发，离线时静默跳过。
        try:
            from happyclaw.infra.control.device_link.manager import (  # noqa: PLC0415
                get_device_link_manager,
            )
            from happyclaw.infra.control.device_link.today import (  # noqa: PLC0415
                TodayCollector,
                set_today_collector,
            )

            device_link_manager = get_device_link_manager()
            today_collector = TodayCollector(
                manager=device_link_manager,
                server=self,
                gateway=gateway,
                cron_manager=cron_mgr,
                agent_repo=self.services.repos.agent_repo,
                session_repo=self.services.repos.session_repo,
                thread_repo=self.services.repos.thread_repo,
                timezone=config.default_timezone,
                config_path=self.paths.root / "device-link" / "today-config.json",
            )
            await today_collector.start()
            set_today_collector(today_collector)
            self._today_collector = today_collector
        except Exception:  # noqa: BLE001
            logger.warning("today collector unavailable", exc_info=True)
            self._today_collector = None

        with _timing.segment("services.agents"):
            # Wiring only: agent graph compilation is deferred to
            # ``_restore_agents_background`` so the socket binds first.
            await registry.boot(restore_agents=False)
        registry.schedule_idle_reclaim_sweep()
        with _timing.segment("services.media"):
            await gateway.refresh_media_backends()

        user_mgr = UserManager(self.services)
        with _timing.segment("services.users"):
            await user_mgr.boot()
        with _timing.segment("services.proactive"):
            await proactive_scheduler.start_all()

        # Single-user mode: login/MFA flows are retired, so nothing enqueues
        # auth challenges or pending TOTP enrolments anymore. The startup prune
        # was the only remaining background writer to those tables; skip it so
        # retained legacy data is not touched.
        with _timing.segment("runtime.bridge"):
            from happyclaw.infra.auth.tokens import PURPOSE_ACCESS, sign_token
            from happyclaw.infra.bridge.manager import BridgeManager, public_base_url_from_config

            services = self.services
            if services is None:
                raise RuntimeError("shared services not ready for bridge")

            def _sign_user_token(user: Any) -> str:
                secret = services.secret_repo.get("jwt")
                if secret is None:
                    raise RuntimeError("jwt secret missing")
                ttl = services.config.access_token_ttl_seconds
                row = services.user_repo.get(int(user.id))
                mfa_version = int(row.mfa_version) if row is not None else 0
                password_version = int(row.password_version) if row is not None else 0
                return sign_token(
                    secret,
                    sub=int(user.id),
                    uname=str(user.username),
                    role=str(user.role),
                    purpose=PURPOSE_ACCESS,
                    ttl_seconds=ttl,
                    mfa_version=mfa_version,
                    password_version=password_version,
                )

            advertise = public_base_url_from_config(config.bind_host, config.port)
            bridge_mgr = BridgeManager(
                bridge_repo=services.bridge_connection_repo,
                secret_repo=services.secret_repo,
                user_repo=services.user_repo,
                advertise_base_url=advertise,
                token_signer=_sign_user_token,
            )

        with _timing.segment("runtime.app_runtime"):
            from happyclaw.infra.server import AppRuntime  # noqa: PLC0415

            self.app_runtime = AppRuntime(
                agent_registry=registry,
                gateway=gateway,
                cron_manager=cron_mgr,
                user_manager=user_mgr,
                proactive_scheduler=proactive_scheduler,
                trajectory_service=trajectory_service,
                bridge_manager=bridge_mgr,
            )

        # Capability warnings + index-job resume are bookkeeping: the warnings
        # probe importlib.metadata and the resume sweeps the documents table, so
        # together they used to hold ``chat_ready`` back by ~1.2s. Run them in the
        # background right after the socket is usable instead.
        asyncio.create_task(self._deferred_knowledge_warmup(), name="knowledge-warmup")

        # Resume Bridge links that opted into auto-reconnect (best-effort).
        async def _resume_bridges() -> None:
            with suppress(Exception):
                await bridge_mgr.resume_auto_connections()

        asyncio.create_task(_resume_bridges(), name="bridge-auto-resume")
        self._agent_restore_task = asyncio.create_task(
            self._restore_agents_background(registry), name="agent-restore"
        )

    async def _deferred_knowledge_warmup(self) -> None:
        """Warn about missing knowledge deps and resume index jobs (never raise)."""
        from happyclaw.infra.utils import startup_timing as _timing  # noqa: PLC0415

        services = self.services
        if services is None:
            return
        try:
            with _timing.segment("runtime.knowledge"):
                from happyclaw.infra.knowledge.gate import (  # noqa: PLC0415
                    warn_if_local_embedding_deps_missing,
                )
                from happyclaw.infra.knowledge.jobs import (  # noqa: PLC0415
                    resume_pending_index_jobs,
                )
                from happyclaw.infra.knowledge.ocr import (  # noqa: PLC0415
                    warn_if_local_ocr_deps_missing,
                )

                await asyncio.to_thread(
                    warn_if_local_embedding_deps_missing,
                    services.settings_repo.get,
                    services.provider_repo,
                )
                await asyncio.to_thread(
                    warn_if_local_ocr_deps_missing,
                    services.settings_repo.get,
                    services.provider_repo,
                )
                # Must stay on the loop: enqueue_index_document creates tasks.
                resume_pending_index_jobs(services)
        except asyncio.CancelledError:
            raise
        except Exception:  # pragma: no cover - boot must survive auxiliary failures
            logger.exception("deferred knowledge warmup failed (non-fatal)")

    async def _restore_agents_background(self, registry: AgentManager) -> None:
        """Start persisted agents after the socket is bound (never raise)."""
        from happyclaw.infra.utils import startup_timing as _timing  # noqa: PLC0415

        started = time.perf_counter()
        try:
            await registry.restore_agents()
        except asyncio.CancelledError:
            raise
        except Exception:  # pragma: no cover - boot must survive any agent failure
            logger.exception("background agent restore failed (non-fatal)")
        finally:
            _timing.emit("agents.restored", (time.perf_counter() - started) * 1000.0)

    async def refresh_plugin_channels(self) -> None:
        """Reconcile only changed kinds and report registration failures to callers."""
        from happyclaw_harness.plugins.registry import PluginRegistry  # noqa: PLC0415

        from happyclaw.infra.errors import ErrorCode, HappyClawError
        from happyclaw.infra.gateway.plugin_channels import (
            changed_plugin_channel_kinds,
            current_registration_errors,
        )

        changed = changed_plugin_channel_kinds(PluginRegistry())
        if self.app_runtime is not None:
            await self.app_runtime.gateway.reload_plugin_channels(
                self._apply_plugin_channels, kinds=changed
            )
        else:
            self._apply_plugin_channels()
        errors = current_registration_errors()
        if errors:
            raise HappyClawError(
                ErrorCode.PLUGIN_INSTALL_FAILED,
                "plugin channel registration failed",
                details={"registration_errors": errors},
            )

    def _apply_plugin_channels(self) -> None:
        """Register plugin-contributed channel kinds with the gateway.

        Called after every plugin load/reload so channel kinds are always in
        sync with the plugin registry. Best-effort: a failure in one plugin's
        registration never blocks boot (already handled inside
        ``apply_plugin_channels``).
        """
        if self.plugin_manager is None:
            return
        try:
            from happyclaw_harness.plugins.registry import PluginRegistry  # noqa: PLC0415

            from happyclaw.infra.gateway.plugin_channels import (
                apply_plugin_channels,  # noqa: PLC0415
            )

            apply_plugin_channels(registry=PluginRegistry())
        except Exception:
            logger.exception("applying plugin channel kinds failed")

    async def stop(self) -> None:
        if not self._started:
            return
        task = self._default_agent_task
        if task is not None and not task.done():
            task.cancel()
            with suppress(asyncio.CancelledError):
                await task
        self._default_agent_task = None
        restore = self._agent_restore_task
        if restore is not None and not restore.done():
            restore.cancel()
            with suppress(asyncio.CancelledError):
                await restore
        self._agent_restore_task = None
        auto_update = self._auto_update_task
        if auto_update is not None and not auto_update.done():
            auto_update.cancel()
            with suppress(asyncio.CancelledError):
                await auto_update
        self._auto_update_task = None
        evolution = self._evolution_task
        if evolution is not None and not evolution.done():
            evolution.cancel()
            with suppress(asyncio.CancelledError):
                await evolution
        self._evolution_task = None
        try:
            from happyclaw.infra.connectors.gateway import agently_auth

            await agently_auth.close()
            collector = getattr(self, "_today_collector", None)
            if collector is not None:
                await collector.stop()
                self._today_collector = None
            if self.app_runtime is not None:
                rt = self.app_runtime
                await rt.proactive_scheduler.shutdown()
                await rt.cron_manager.shutdown()
                await rt.gateway.shutdown()
                await rt.agent_registry.shutdown()
                await rt.user_manager.shutdown_all()
            from happyclaw.infra.backend.browse import dispose_all_browse_sessions

            dispose_all_browse_sessions()
        finally:
            if self.services is not None:
                self.services.db.close()
            self.services = None
            self.app_runtime = None
            self._started = False
            logger.info("happyclaw server stopped")

    # ----- helpers -----

    def _setup_logging(self) -> None:
        log_dir = self.paths.logs_dir
        log_dir.mkdir(parents=True, exist_ok=True)
        log_path = self.paths.log

        # Migrate the legacy single-file log (~/.happyclaw/happyclaw.log) into the new logs dir.
        legacy = self.paths.root / "happyclaw.log"
        if legacy.exists() and not log_path.exists():
            with suppress(OSError):
                legacy.replace(log_path)

        retention_days = _parse_log_retention_days()
        max_bytes = _parse_log_max_bytes()
        compress_rotated = _parse_log_compress()
        _migrate_legacy_rotated_logs(log_dir)
        handler = _build_log_handler(
            log_path,
            retention_days,
            max_bytes=max_bytes,
            compress_rotated=compress_rotated,
        )
        _purge_stale_logs(log_dir, retention_days)
        # Catch up: gzip older plains, leave the newest rotated file plain (delaycompress).
        delaycompress_rotated_logs(log_dir, enabled=compress_rotated)

        root = logging.getLogger()
        _attach_log_handler(root, handler)
        # Persist framework (uvicorn) request/error logs into the same file too.
        for name in ("uvicorn", "uvicorn.access", "uvicorn.error"):
            _attach_log_handler(logging.getLogger(name), handler)

        level = os.environ.get("HAPPYCLAW_LOG_LEVEL", "info").upper()
        root.setLevel(getattr(logging, level, logging.INFO))
        if root.level > logging.DEBUG:
            # httpx logs full request URLs at INFO, leaking query-string
            # secrets (OAuth access_token, corpsecret) into the log file.
            logging.getLogger("httpx").setLevel(logging.WARNING)
            logging.getLogger("httpcore").setLevel(logging.WARNING)
