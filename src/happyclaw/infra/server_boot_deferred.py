"""HappyClawServer deferred helpers — wizard password, default agent bootstrap, JWT secret.

Split out of :mod:`happyclaw.infra.server_boot` so the main boot phase methods
(``_prepare_runtime`` / ``_boot_runtime`` / ``_run_startup_selfcheck`` /
``_setup_logging``) stay colocated. Cross-mixin state comes from
:class:`~happyclaw.infra.server_boot.ServerBootMixin`.
"""

from __future__ import annotations

import asyncio
import logging
import os
import time
from pathlib import Path

from happyclaw.infra.server_boot import ServerBootMixin

logger = logging.getLogger("happyclaw.infra.server")


class ServerDeferredMixin(ServerBootMixin):
    """Deferred helpers that run after the listener is bound."""

    def _schedule_default_agent_bootstrap(self) -> None:
        """Create the default ``main`` expert right after the server starts.

        Fire-and-forget on purpose: first paint (``/api/health``) must never
        wait for market pulls or workspace seeding. Any failure is logged and
        ignored — the user can still create an expert by hand. Tests opt out
        with ``HAPPYCLAW_DISABLE_DEFAULT_AGENT=1``.
        """
        disabled = os.environ.get("HAPPYCLAW_DISABLE_DEFAULT_AGENT", "").strip().lower()
        if disabled in {"1", "true", "yes", "on"}:
            return
        self._default_agent_task = asyncio.create_task(self._bootstrap_default_agent())

    async def _bootstrap_default_agent(self) -> None:
        from happyclaw.infra.utils import startup_timing as _timing  # noqa: PLC0415

        started = time.perf_counter()
        queued_ms = _timing.since_mark_ms("services.done")
        status = "ok"
        try:
            if self.services is None:
                return
            from happyclaw.infra.agents.experts.default_agent import (  # noqa: PLC0415
                SETUP_DEFAULT_AGENT_ID,
                try_bootstrap_default_agent,
            )

            await try_bootstrap_default_agent(
                self,
                user_id=self.services.owner.owner_id(),
                agent_id=SETUP_DEFAULT_AGENT_ID,
            )
        except Exception:  # pragma: no cover - non-fatal by design
            status = "failed"
            logger.exception("default agent bootstrap failed (non-fatal)")
        finally:
            _timing.emit(
                "default_agent",
                (time.perf_counter() - started) * 1000.0,
                status=status,
                queued_after_boot_ms=None if queued_ms is None else round(queued_ms, 1),
            )

    def _emit_wizard_password(self, *, user_count: int) -> None:
        # Single-user mode: no setup wizard account and no one-time password
        # file. Existing ``happyclaw-login.txt`` files stay on disk untouched.
        logger.info(
            "single-user mode: skipping first-run wizard password (user_count=%s)", user_count
        )
        return

    def _legacy_emit_wizard_password(self, *, user_count: int) -> None:
        from happyclaw.infra.setup import password_file as _wizard_pw  # noqa: PLC0415

        config = self.config
        if config is None:
            return
        wizard_home = self.paths.root
        if config.require_setup_password:
            try:
                new_pw = _wizard_pw.boot_self_heal(
                    wizard_home,
                    user_count=user_count,
                    legacy_home=Path.home(),
                )
            except OSError as err:
                logger.warning("wizard self-heal failed: %s", err)
                new_pw = None
        else:
            new_pw = None
        if new_pw is not None:
            file_path = _wizard_pw.resolve_password_path(wizard_home, legacy_home=Path.home())
            try:
                rel = file_path.relative_to(Path.home())
                display_file = f"~/{rel.as_posix()}"
            except ValueError:
                display_file = str(file_path)
            file_label = f"File: {display_file}"
            if len(file_label) > 54:
                file_label = f"File: ...{str(file_path)[-(54 - 9) :]}"
            banner = (
                "\n\033[33m"
                "╔══════════════════════════════════════════════════════════╗\n"
                "║  HappyClaw first-run wizard password (one-time use):          ║\n"
                f"║  {new_pw:<54}  ║\n"
                "║  Open the dashboard and paste it into the setup wizard.  ║\n"
                f"║  {file_label:<54}  ║\n"
                "╚══════════════════════════════════════════════════════════╝"
                "\033[0m\n"
            )
            print(banner, flush=True)
            logger.info(
                "wizard password generated; file=%s",
                file_path,
            )

    def _ensure_jwt_secret(self) -> None:
        assert self.services is not None
        self.services.secret_repo.get_or_create("jwt", lambda: os.urandom(32))
