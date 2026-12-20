"""Auto-update loop: policy gating, install and failure rollback."""

from __future__ import annotations

from pathlib import Path
from typing import Any, cast

from happyclaw.infra.setup.auto_update import (
    LAST_CHECK_AT_KEY,
    LAST_CHECK_VERSION_KEY,
    AutoUpdateLoop,
    read_policy,
    write_policy,
)
from happyclaw.infra.setup.self_update import PyPIInfo, UpgradeResult
from happyclaw.infra.setup.upgrade_guard import UpgradeGuard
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


class FakeUpgrade:
    def __init__(self, results: list[UpgradeResult]) -> None:
        self.results = results
        self.calls: list[dict[str, Any]] = []

    def __call__(self, **kwargs: Any) -> UpgradeResult:
        self.calls.append(kwargs)
        return self.results.pop(0)


def _info(version: str) -> PyPIInfo:
    return PyPIInfo(version=version, latest_stable=version)


def _loop(
    tmp_path: Path,
    settings: FakeSettings,
    version: Version,
    *,
    info: PyPIInfo | None,
    upgrade: FakeUpgrade,
) -> tuple[AutoUpdateLoop, UpgradeGuard]:
    guard = UpgradeGuard(
        paths=PathLayout(tmp_path / "home"),
        settings_repo=cast(Any, settings),
        current_version=version,
        clock=lambda: 1_000,
    )
    loop = AutoUpdateLoop(
        settings_repo=cast(Any, settings),
        guard=guard,
        fetch=lambda: info,
        upgrade=upgrade,
        current_version=version,
    )
    return loop, guard


async def test_auto_check_off_skips_network(tmp_path: Path) -> None:
    settings = FakeSettings()
    write_policy(cast(Any, settings), {"auto_check": False})
    upgrade = FakeUpgrade([])
    loop, _ = _loop(
        tmp_path, settings, Version("1.0.3"), info=_info("1.0.4"), upgrade=upgrade
    )

    assert await loop.tick() == {"skipped": "auto_check_off"}
    assert upgrade.calls == []


async def test_up_to_date_records_last_check(tmp_path: Path) -> None:
    settings = FakeSettings()
    upgrade = FakeUpgrade([])
    loop, _ = _loop(
        tmp_path, settings, Version("1.0.4"), info=_info("1.0.4"), upgrade=upgrade
    )

    summary = await loop.tick()

    assert summary["skipped"] == "up_to_date"
    assert settings.data[LAST_CHECK_AT_KEY]
    assert settings.data[LAST_CHECK_VERSION_KEY] == "1.0.4"


async def test_update_available_without_auto_install(tmp_path: Path) -> None:
    settings = FakeSettings()
    upgrade = FakeUpgrade([])
    loop, guard = _loop(
        tmp_path, settings, Version("1.0.3"), info=_info("1.0.4"), upgrade=upgrade
    )

    summary = await loop.tick()

    assert summary["has_update"] == "1.0.4"
    assert upgrade.calls == []
    assert guard.attempts() == []


async def test_auto_install_records_attempt(tmp_path: Path) -> None:
    settings = FakeSettings()
    write_policy(cast(Any, settings), {"auto_install": True})
    upgrade = FakeUpgrade([UpgradeResult(success=True, installed_version="1.0.4")])
    loop, guard = _loop(
        tmp_path, settings, Version("1.0.3"), info=_info("1.0.4"), upgrade=upgrade
    )

    summary = await loop.tick()

    assert summary["installed"] == "1.0.4"
    assert upgrade.calls == [{"version": "1.0.4"}]
    assert guard.attempts()[0].status == "pending"


async def test_failure_rolls_back_to_previous_version(tmp_path: Path) -> None:
    settings = FakeSettings()
    write_policy(cast(Any, settings), {"auto_install": True})
    upgrade = FakeUpgrade(
        [
            UpgradeResult(success=False, error="mirror down"),
            UpgradeResult(success=True, installed_version="1.0.3"),
        ]
    )
    loop, guard = _loop(
        tmp_path, settings, Version("1.0.3"), info=_info("1.0.4"), upgrade=upgrade
    )

    summary = await loop.tick()

    assert summary["rolled_back_to"] == "1.0.3"
    assert upgrade.calls[1] == {"version": "1.0.3", "allow_downgrade": True}
    assert guard.attempts()[0].status == "rolled_back"


async def test_policy_defaults_and_roundtrip(tmp_path: Path) -> None:
    settings = FakeSettings()
    assert read_policy(cast(Any, settings)) == {
        "auto_check": True,
        "auto_install": False,
        "rollback_on_failure": True,
    }

    updated = write_policy(cast(Any, settings), {"auto_install": True})
    assert updated["auto_install"] is True
    assert settings.data["update.auto_install"] == "true"
