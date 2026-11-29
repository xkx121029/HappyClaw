"""Tests for the desktop shell ownership boundary (HAPPYCLAW_DESKTOP_SHELL=1)."""

from __future__ import annotations

import os
from collections.abc import Iterator
from pathlib import Path
from typing import Any

import pytest
from fastapi import BackgroundTasks, Request

from happyclaw.infra.desktop import (
    SHELL_OWNED_ENV_KEYS,
    desktop_shell_enabled,
    shell_owned_env_key,
)
from happyclaw.infra.utils.env_file import apply_env_file, apply_env_file_replace, save_env_file


@pytest.fixture(autouse=True)
def _isolate_process_env() -> Iterator[None]:
    """``apply_env_file`` writes straight into ``os.environ``, outside monkeypatch.

    Without this snapshot, a test that applies an env file leaks keys such as
    ``HAPPYCLAW_REQUIRE_SETUP_PASSWORD=0`` into every later module in the run (for
    example ``test_config.py``, which asserts the default is ``True``).
    """
    before = dict(os.environ)
    yield
    os.environ.clear()
    os.environ.update(before)


def test_desktop_shell_enabled_detects_flag(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.delenv("HAPPYCLAW_DESKTOP_SHELL", raising=False)
    assert desktop_shell_enabled() is False
    monkeypatch.setenv("HAPPYCLAW_DESKTOP_SHELL", "1")
    assert desktop_shell_enabled() is True
    monkeypatch.setenv("HAPPYCLAW_DESKTOP_SHELL", "true")
    assert desktop_shell_enabled() is True


def test_shell_owned_env_keys_covers_bind_and_identity() -> None:
    for key in ("HAPPYCLAW_DESKTOP_SHELL", "HAPPYCLAW_GREEN_PACKAGES", "HAPPYCLAW_BIND_HOST", "HAPPYCLAW_PORT"):
        assert key in SHELL_OWNED_ENV_KEYS


def test_policy_keys_are_pinned_only_inside_the_desktop_shell(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.delenv("HAPPYCLAW_DESKTOP_SHELL", raising=False)
    assert shell_owned_env_key("HAPPYCLAW_PORT") is True
    assert shell_owned_env_key("HAPPYCLAW_REQUIRE_SETUP_PASSWORD") is False
    # The shell no longer pins the token TTL: sessions are renewed instead.
    assert shell_owned_env_key("HAPPYCLAW_ACCESS_TOKEN_TTL") is False

    monkeypatch.setenv("HAPPYCLAW_DESKTOP_SHELL", "1")
    assert shell_owned_env_key("HAPPYCLAW_REQUIRE_SETUP_PASSWORD") is True
    assert shell_owned_env_key("HAPPYCLAW_ACCESS_TOKEN_TTL") is False


def test_apply_env_file_cannot_re_enable_the_setup_password(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setenv("HAPPYCLAW_DESKTOP_SHELL", "1")
    monkeypatch.setenv("HAPPYCLAW_REQUIRE_SETUP_PASSWORD", "0")
    path = tmp_path / "env"
    save_env_file(path, {"HAPPYCLAW_REQUIRE_SETUP_PASSWORD": "1"})
    apply_env_file(path)
    assert os.environ["HAPPYCLAW_REQUIRE_SETUP_PASSWORD"] == "0"


def test_apply_env_file_keeps_policy_keys_writable_without_the_shell(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.delenv("HAPPYCLAW_DESKTOP_SHELL", raising=False)
    monkeypatch.delenv("HAPPYCLAW_REQUIRE_SETUP_PASSWORD", raising=False)
    path = tmp_path / "env"
    save_env_file(path, {"HAPPYCLAW_REQUIRE_SETUP_PASSWORD": "0"})
    apply_env_file(path)
    assert os.environ["HAPPYCLAW_REQUIRE_SETUP_PASSWORD"] == "0"


def test_apply_env_file_never_overrides_shell_owned_keys(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    path = tmp_path / "env"
    save_env_file(path, {"HAPPYCLAW_PORT": "9999", "HAPPYCLAW_DESKTOP_SHELL": "0", "KEEP": "yes"})
    monkeypatch.setenv("HAPPYCLAW_PORT", "12345")
    monkeypatch.setenv("HAPPYCLAW_DESKTOP_SHELL", "1")
    apply_env_file(path)
    assert os.environ["HAPPYCLAW_PORT"] == "12345"
    assert os.environ["HAPPYCLAW_DESKTOP_SHELL"] == "1"
    assert os.environ["KEEP"] == "yes"


def test_apply_env_file_replace_keeps_shell_owned_keys(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    path = tmp_path / "env"
    monkeypatch.setenv("HAPPYCLAW_HOME", "/shell/home")
    save_env_file(path, {})
    apply_env_file_replace(path, previous={"HAPPYCLAW_HOME": "/file/home"})
    assert os.environ["HAPPYCLAW_HOME"] == "/shell/home"


def _fake_env_server(root: Path) -> Any:
    return type("Server", (), {"paths": type("Paths", (), {"root": root})()})()


@pytest.mark.asyncio
async def test_envs_api_rejects_shell_owned_key_write(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    from happyclaw.api.routers import envs as envs_router
    from happyclaw.infra.errors import HappyClawError

    server = _fake_env_server(tmp_path)
    with pytest.raises(HappyClawError):
        await envs_router.batch_save_envs(
            {"HAPPYCLAW_PORT": "8088"},
            _=None,
            server=server,
        )


@pytest.mark.asyncio
async def test_envs_api_rejects_shell_owned_key_delete(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    from happyclaw.api.routers import envs as envs_router
    from happyclaw.infra.errors import HappyClawError

    server = _fake_env_server(tmp_path)
    with pytest.raises(HappyClawError):
        await envs_router.delete_env("HAPPYCLAW_DESKTOP_SHELL", _=None, server=server)


@pytest.mark.asyncio
async def test_envs_api_rejects_policy_key_write_inside_the_shell(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    from happyclaw.api.routers import envs as envs_router
    from happyclaw.infra.errors import HappyClawError

    monkeypatch.setenv("HAPPYCLAW_DESKTOP_SHELL", "1")
    server = _fake_env_server(tmp_path)
    with pytest.raises(HappyClawError):
        await envs_router.batch_save_envs(
            {"HAPPYCLAW_REQUIRE_SETUP_PASSWORD": "1"},
            _=None,
            server=server,
        )


@pytest.mark.asyncio
async def test_update_api_rejects_when_shell_owned(monkeypatch: pytest.MonkeyPatch) -> None:
    from happyclaw.api.routers import update as update_router
    from happyclaw.infra.errors import ErrorCode, HappyClawError

    monkeypatch.setenv("HAPPYCLAW_DESKTOP_SHELL", "1")
    monkeypatch.setattr(update_router, "get_editable_path", lambda: None)
    monkeypatch.setattr(update_router, "get_local_version", lambda: "1.0.0")
    monkeypatch.setattr(update_router, "detect_service_mode", lambda: None)

    # /status returns a benign shell-owned payload, never probing PyPI.
    status = await update_router.update_status(_=None, server=None)
    assert status["updates_managed_by_shell"] is True
    assert status["has_update"] is False

    # Mutating endpoints are rejected before any work.
    with pytest.raises(HappyClawError) as exc:
        await update_router.check_for_updates(_=None, server=None)
    assert exc.value.code == ErrorCode.FORBIDDEN

    with pytest.raises(HappyClawError) as exc:
        await update_router.update_settings(
            update_router.UpdateSettingsBody(stable_only=False), server=None, _=None
        )
    assert exc.value.code == ErrorCode.FORBIDDEN

    with pytest.raises(HappyClawError) as exc:
        await update_router.trigger_upgrade(
            request=Request({"type": "http", "headers": []}),
            body=update_router.UpgradeBody(),
            server=None,
            _=None,
        )
    assert exc.value.code == ErrorCode.FORBIDDEN

    with pytest.raises(HappyClawError) as exc:
        await update_router.restart_service_endpoint(BackgroundTasks(), server=None, _=None)
    assert exc.value.code == ErrorCode.FORBIDDEN


def test_self_update_run_upgrade_refuses_shell_owned(monkeypatch: pytest.MonkeyPatch) -> None:
    from happyclaw.infra.setup import self_update

    monkeypatch.setenv("HAPPYCLAW_DESKTOP_SHELL", "1")
    result = self_update.run_upgrade(version="9.9.9")
    assert result.success is False
    assert "shell" in (result.error or "")


def test_cli_update_refuses_shell_owned(monkeypatch: pytest.MonkeyPatch) -> None:
    from happyclaw.cli.commands.update import update

    monkeypatch.setenv("HAPPYCLAW_DESKTOP_SHELL", "1")
    with pytest.raises(SystemExit) as exc:
        update.callback(check=False, yes=True, verbose=False, allow_prerelease=False)
    assert exc.value.code == 1
