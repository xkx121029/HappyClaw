"""Upgrade guard: attempt ledger, boot confirmation and rollback target.

The installer itself is unchanged. This module wraps it with a small ledger so
an upgrade that never becomes the running version is detected on the next boot
and can be rolled back to the version that was known good.
"""

from __future__ import annotations

import time
from collections.abc import Callable
from typing import TYPE_CHECKING, Any

from happyclaw.infra.evolution.models import UpgradeAttempt
from happyclaw.infra.evolution.storage import JsonStore
from happyclaw.infra.evolution.targets import evolution_root
from happyclaw.infra.setup.self_update import get_local_version
from happyclaw.infra.utils.paths import PathLayout
from happyclaw.infra.utils.ulid import new_ulid

if TYPE_CHECKING:
    from happyclaw.infra.db.repos.settings import SettingsRepo

ATTEMPTS_FILE = "upgrades/attempts.json"
MAX_ATTEMPTS = 50
MAX_UNCONFIRMED_BOOTS = 2
LAST_GOOD_KEY = "update.last_good_version"


class UpgradeGuard:
    """Track upgrade attempts and decide whether a rollback is warranted."""

    def __init__(
        self,
        *,
        paths: PathLayout,
        settings_repo: SettingsRepo | None = None,
        current_version: Callable[[], str] = get_local_version,
        clock: Callable[[], float] = time.time,
    ) -> None:
        self._paths = paths
        self._settings = settings_repo
        self._current_version = current_version
        self._clock = clock
        self._store = JsonStore(evolution_root(paths))

    # -- ledger -----------------------------------------------------------

    def attempts(self, *, limit: int = 20) -> list[UpgradeAttempt]:
        payload = self._store.read(ATTEMPTS_FILE, [])
        if not isinstance(payload, list):
            return []
        items = [UpgradeAttempt.from_dict(item) for item in payload if isinstance(item, dict)]
        items.sort(key=lambda item: item.started_at, reverse=True)
        return items[: max(int(limit), 1)]

    def begin(
        self,
        *,
        target_version: str,
        channel: str = "stable",
        auto: bool = False,
    ) -> UpgradeAttempt:
        attempt = UpgradeAttempt(
            id=new_ulid(),
            from_version=self._current_version(),
            to_version=(target_version or "").strip(),
            channel=(channel or "stable").strip() or "stable",
            auto=bool(auto),
            status="pending",
            started_at=int(self._clock()),
        )
        items = self._load_all()
        items.insert(0, attempt)
        self._save_all(items[:MAX_ATTEMPTS])
        return attempt

    def finish(
        self,
        attempt_id: str,
        *,
        success: bool,
        error: str | None = None,
    ) -> UpgradeAttempt | None:
        items = self._load_all()
        updated: UpgradeAttempt | None = None
        for item in items:
            if item.id != attempt_id:
                continue
            if success:
                # Installed but not yet running: the next boot confirms it.
                item.status = "pending"
                item.error = None
            else:
                item.status = "failed"
                item.finished_at = int(self._clock())
                item.error = error or "升级失败"
            updated = item
            break
        if updated is not None:
            self._save_all(items)
        return updated

    def confirm_startup(self) -> dict[str, Any]:
        """Reconcile pending attempts with the version that actually booted."""
        current = self._current_version()
        items = self._load_all()
        confirmed: list[str] = []
        rollback_recommended = False
        changed = False
        for item in items:
            if item.status != "pending":
                continue
            changed = True
            if item.to_version and item.to_version == current:
                item.status = "confirmed"
                item.finished_at = int(self._clock())
                item.boots = 0
                confirmed.append(item.id)
                self._set_last_good(current)
                continue
            item.boots += 1
            if item.boots >= MAX_UNCONFIRMED_BOOTS:
                item.status = "failed"
                item.finished_at = int(self._clock())
                item.error = (
                    f"升级到 {item.to_version} 后连续 {item.boots} 次启动仍未生效"
                )
                item.rollback_recommended = True
                rollback_recommended = True
        if changed:
            self._save_all(items)
        return {
            "current_version": current,
            "confirmed": confirmed,
            "rollback_recommended": rollback_recommended,
        }

    def rollback_target(self) -> UpgradeAttempt | None:
        """Return the newest attempt whose previous version is not running now."""
        current = self._current_version()
        for item in self.attempts(limit=MAX_ATTEMPTS):
            if not item.from_version or item.from_version == current:
                continue
            if item.status in {"confirmed", "failed"}:
                return item
        return None

    def mark_rolled_back(self, attempt_id: str) -> UpgradeAttempt | None:
        items = self._load_all()
        updated: UpgradeAttempt | None = None
        for item in items:
            if item.id != attempt_id:
                continue
            item.status = "rolled_back"
            item.finished_at = int(self._clock())
            item.rollback_recommended = False
            updated = item
            break
        if updated is not None:
            self._save_all(items)
        return updated

    def last_good_version(self) -> str | None:
        if self._settings is None:
            return None
        raw = self._settings.get(LAST_GOOD_KEY)
        if not raw:
            return None
        return raw.strip() or None

    # -- internals --------------------------------------------------------

    def _set_last_good(self, version: str) -> None:
        if self._settings is not None and version:
            self._settings.set(LAST_GOOD_KEY, version)

    def _load_all(self) -> list[UpgradeAttempt]:
        payload = self._store.read(ATTEMPTS_FILE, [])
        if not isinstance(payload, list):
            return []
        return [UpgradeAttempt.from_dict(item) for item in payload if isinstance(item, dict)]

    def _save_all(self, items: list[UpgradeAttempt]) -> None:
        self._store.write(ATTEMPTS_FILE, [item.to_dict() for item in items])


__all__ = [
    "ATTEMPTS_FILE",
    "LAST_GOOD_KEY",
    "MAX_ATTEMPTS",
    "MAX_UNCONFIRMED_BOOTS",
    "UpgradeGuard",
]
