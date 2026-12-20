"""Background auto-check / auto-install loop for HappyClaw upgrades.

The loop is deliberately thin: it reads a policy from the settings KV store,
asks PyPI for the newest stable release, and — only when auto-install is on —
runs the existing installer through :class:`UpgradeGuard`. A failed install is
rolled back to the version that was running before, when the policy allows it.
"""

from __future__ import annotations

import asyncio
import logging
import time
from collections.abc import Awaitable, Callable
from typing import TYPE_CHECKING, Any

from happyclaw.infra.setup.self_update import (
    PyPIInfo,
    UpgradeResult,
    fetch_pypi_info,
    get_local_version,
    is_newer,
    run_upgrade,
)
from happyclaw.infra.setup.upgrade_guard import UpgradeGuard

if TYPE_CHECKING:
    from happyclaw.infra.db.repos.settings import SettingsRepo

logger = logging.getLogger(__name__)

POLICY_KEYS: dict[str, str] = {
    "auto_check": "update.auto_check",
    "auto_install": "update.auto_install",
    "rollback_on_failure": "update.rollback_on_failure",
}
POLICY_DEFAULTS: dict[str, bool] = {
    "auto_check": True,
    "auto_install": False,
    "rollback_on_failure": True,
}
LAST_CHECK_AT_KEY = "update.last_auto_check_at"
LAST_CHECK_VERSION_KEY = "update.last_auto_check_version"

_TRUTHY = frozenset({"1", "true", "yes", "on"})
_FALSY = frozenset({"0", "false", "no", "off"})


def _parse_bool(raw: str | None, default: bool) -> bool:
    if raw is None or not raw.strip():
        return default
    value = raw.strip().lower()
    if value in _TRUTHY:
        return True
    if value in _FALSY:
        return False
    return default


def read_policy(settings_repo: SettingsRepo | None) -> dict[str, bool]:
    policy = dict(POLICY_DEFAULTS)
    if settings_repo is None:
        return policy
    for name, key in POLICY_KEYS.items():
        policy[name] = _parse_bool(settings_repo.get(key), POLICY_DEFAULTS[name])
    return policy


def write_policy(
    settings_repo: SettingsRepo | None, values: dict[str, bool]
) -> dict[str, bool]:
    if settings_repo is not None:
        for name, value in values.items():
            key = POLICY_KEYS.get(name)
            if key is None:
                continue
            settings_repo.set(key, "true" if value else "false")
    return read_policy(settings_repo)


class AutoUpdateLoop:
    """Periodic check that can install a newer release when allowed."""

    def __init__(
        self,
        *,
        settings_repo: SettingsRepo | None,
        guard: UpgradeGuard,
        interval_s: float = 6 * 3600,
        first_delay_s: float = 60,
        fetch: Callable[[], PyPIInfo | None] = fetch_pypi_info,
        upgrade: Callable[..., UpgradeResult] = run_upgrade,
        current_version: Callable[[], str] = get_local_version,
        sleep: Callable[[float], Awaitable[None]] = asyncio.sleep,
    ) -> None:
        self._settings = settings_repo
        self._guard = guard
        self._interval_s = max(float(interval_s), 60.0)
        self._first_delay_s = max(float(first_delay_s), 0.0)
        self._fetch = fetch
        self._upgrade = upgrade
        self._current_version = current_version
        self._sleep = sleep

    async def run(self) -> None:
        await self._sleep(self._first_delay_s)
        while True:
            try:
                await self.tick()
            except asyncio.CancelledError:
                raise
            except Exception:  # pragma: no cover - defensive, loop must survive
                logger.exception("自动升级检查失败（非致命）")
            await self._sleep(self._interval_s)

    async def tick(self) -> dict[str, Any]:
        policy = read_policy(self._settings)
        if not policy["auto_check"]:
            return {"skipped": "auto_check_off"}
        info = await asyncio.to_thread(self._fetch)
        if info is None:
            return {"skipped": "unreachable"}
        current = self._current_version()
        latest = info.latest_stable or info.version
        self._record_check(latest)
        if not latest or not is_newer(latest, current):
            return {"skipped": "up_to_date", "current_version": current}
        if not policy["auto_install"]:
            return {"has_update": latest, "current_version": current}

        attempt = self._guard.begin(target_version=latest, channel="stable", auto=True)
        result = await asyncio.to_thread(self._upgrade, version=latest)
        if result.success:
            self._guard.finish(attempt.id, success=True)
            return {"installed": latest, "attempt_id": attempt.id}
        self._guard.finish(attempt.id, success=False, error=result.error)
        summary: dict[str, Any] = {
            "failed": result.error or "upgrade failed",
            "attempt_id": attempt.id,
        }
        if policy["rollback_on_failure"] and attempt.from_version:
            rollback = await asyncio.to_thread(
                self._upgrade, version=attempt.from_version, allow_downgrade=True
            )
            if rollback.success:
                self._guard.mark_rolled_back(attempt.id)
                summary["rolled_back_to"] = attempt.from_version
            else:
                summary["rollback_error"] = rollback.error or "rollback failed"
        return summary

    def _record_check(self, latest: str | None) -> None:
        if self._settings is None:
            return
        self._settings.set(LAST_CHECK_AT_KEY, str(int(time.time())))
        if latest:
            self._settings.set(LAST_CHECK_VERSION_KEY, latest)


__all__ = [
    "LAST_CHECK_AT_KEY",
    "LAST_CHECK_VERSION_KEY",
    "POLICY_DEFAULTS",
    "POLICY_KEYS",
    "AutoUpdateLoop",
    "read_policy",
    "write_policy",
]
