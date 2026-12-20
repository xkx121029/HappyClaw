"""Upgrade ledger: boot confirmation and rollback targeting."""

from __future__ import annotations

from pathlib import Path
from typing import Any, cast

from happyclaw.infra.setup.upgrade_guard import LAST_GOOD_KEY, UpgradeGuard
from happyclaw.infra.utils.paths import PathLayout


class FakeSettings:
    def __init__(self) -> None:
        self.data: dict[str, str] = {}

    def get(self, key: str) -> str | None:
        return self.data.get(key)

    def set(self, key: str, value: str) -> None:
        self.data[key] = value


class Version:
    def __init__(self, value: str) -> None:
        self.value = value

    def __call__(self) -> str:
        return self.value


def _guard(home: Path, settings: FakeSettings, version: Version) -> UpgradeGuard:
    return UpgradeGuard(
        paths=PathLayout(home),
        settings_repo=cast(Any, settings),
        current_version=version,
        clock=lambda: 1_000,
    )


def test_boot_confirms_installed_version(tmp_path: Path) -> None:
    settings = FakeSettings()
    version = Version("1.0.3")
    guard = _guard(tmp_path / "home", settings, version)

    attempt = guard.begin(target_version="1.0.4")
    assert attempt.status == "pending"
    assert attempt.from_version == "1.0.3"

    version.value = "1.0.4"
    summary = guard.confirm_startup()

    assert summary["confirmed"] == [attempt.id]
    assert settings.data[LAST_GOOD_KEY] == "1.0.4"
    assert guard.attempts()[0].status == "confirmed"


def test_two_unconfirmed_boots_flag_rollback(tmp_path: Path) -> None:
    settings = FakeSettings()
    version = Version("1.0.3")
    guard = _guard(tmp_path / "home", settings, version)

    attempt = guard.begin(target_version="1.0.4")

    first = guard.confirm_startup()
    assert first["rollback_recommended"] is False
    second = guard.confirm_startup()

    assert second["rollback_recommended"] is True
    stored = guard.attempts()[0]
    assert stored.id == attempt.id
    assert stored.status == "failed"
    assert stored.rollback_recommended is True


def test_rollback_target_points_at_previous_version(tmp_path: Path) -> None:
    settings = FakeSettings()
    version = Version("1.0.3")
    guard = _guard(tmp_path / "home", settings, version)

    guard.begin(target_version="1.0.4")
    version.value = "1.0.4"
    guard.confirm_startup()

    target = guard.rollback_target()
    assert target is not None
    assert target.to_version == "1.0.4"
    assert target.from_version == "1.0.3"

    guard.mark_rolled_back(target.id)
    assert guard.attempts()[0].status == "rolled_back"


def test_install_success_stays_pending_until_boot(tmp_path: Path) -> None:
    settings = FakeSettings()
    version = Version("1.0.3")
    guard = _guard(tmp_path / "home", settings, version)

    attempt = guard.begin(target_version="1.0.4")
    guard.finish(attempt.id, success=True)

    stored = guard.attempts()[0]
    assert stored.status == "pending"
    assert stored.error is None


def test_install_failure_marks_failed(tmp_path: Path) -> None:
    settings = FakeSettings()
    version = Version("1.0.3")
    guard = _guard(tmp_path / "home", settings, version)

    attempt = guard.begin(target_version="1.0.4")
    guard.finish(attempt.id, success=False, error="all mirrors failed")

    stored = guard.attempts()[0]
    assert stored.status == "failed"
    assert stored.error == "all mirrors failed"


def test_ledger_survives_a_new_guard(tmp_path: Path) -> None:
    settings = FakeSettings()
    version = Version("1.0.3")
    home = tmp_path / "home"
    first = _guard(home, settings, version)
    first.begin(target_version="1.0.4")

    reopened = _guard(home, settings, version)
    assert [item.to_version for item in reopened.attempts()] == ["1.0.4"]
