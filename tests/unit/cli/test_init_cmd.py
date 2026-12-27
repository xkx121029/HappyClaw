"""Unit tests for `happyclaw init`."""

from __future__ import annotations

import json
import os
from pathlib import Path

import pytest
from click.testing import CliRunner

from happyclaw.cli.main import cli


@pytest.fixture
def fake_home(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Path:
    happyclaw_home = tmp_path / ".happyclaw"
    monkeypatch.setenv("HOME", str(tmp_path))
    monkeypatch.setenv("HAPPYCLAW_HOME", str(happyclaw_home))
    monkeypatch.setattr(Path, "home", classmethod(lambda cls: tmp_path))
    for key in list(os.environ):
        if key.startswith("HAPPYCLAW_DATABASE_"):
            monkeypatch.delenv(key, raising=False)
    return tmp_path


def test_init_non_interactive_creates_admin(fake_home: Path) -> None:
    runner = CliRunner()
    result = runner.invoke(
        cli,
        [
            "init",
            "--admin-username",
            "alice",
            "--admin-password",
            "Wonderland1",
            "--yes",
        ],
    )
    assert result.exit_code == 0, result.output
    assert (fake_home / ".happyclaw").is_dir()
    assert (fake_home / ".happyclaw" / "happyclaw.db").is_file()
    # New catalog plugins are installed via the marketplace, not auto-seeded.
    weather = fake_home / ".happyclaw" / "plugins" / "weather" / "plugin.yaml"
    assert not weather.is_file()
    cfg = json.loads((fake_home / ".happyclaw" / "config.json").read_text(encoding="utf-8"))
    assert "weather" not in (cfg.get("plugins") or {})

    from happyclaw.infra.db.pool import SqlitePool
    from happyclaw.infra.db.repos.users import UserRepo
    from happyclaw.infra.utils.paths import PathLayout

    paths = PathLayout(fake_home / ".happyclaw")
    db = SqlitePool(paths.db)
    row = UserRepo(db).get_by_username("alice")
    assert row is not None
    assert row.role == "admin"


def test_init_allows_sidecar_files_without_database(fake_home: Path) -> None:
    """NAS / Docker shares often have login.txt before the first happyclaw.db exists."""
    home = fake_home / ".happyclaw"
    home.mkdir()
    (home / "happyclaw-login.txt").write_text("placeholder\n", encoding="utf-8")
    runner = CliRunner()
    result = runner.invoke(
        cli,
        [
            "init",
            "--admin-username",
            "alice",
            "--admin-password",
            "Wonderland1",
            "--yes",
        ],
    )
    assert result.exit_code == 0, result.output
    assert (home / "happyclaw.db").is_file()
    assert (home / "happyclaw-login.txt").read_text(encoding="utf-8") == "placeholder\n"


def test_init_refuses_to_overwrite_without_force(fake_home: Path) -> None:
    runner = CliRunner()
    args = [
        "init",
        "--admin-username",
        "alice",
        "--admin-password",
        "TestPass12",
        "--yes",
    ]
    r1 = runner.invoke(cli, args)
    assert r1.exit_code == 0
    r2 = runner.invoke(cli, args)
    assert r2.exit_code != 0
    out = (r2.output + (r2.stderr if hasattr(r2, "stderr") else "")).lower()
    assert "already" in out or "exists" in out


def test_init_force_keeps_install_runtime(fake_home: Path) -> None:
    if os.name == "nt":
        pytest.skip("Windows may lock SQLite during init force reset")
    home = fake_home / ".happyclaw"
    runner = CliRunner()
    first = runner.invoke(
        cli,
        ["init", "--admin-username", "alice", "--admin-password", "TestPass12", "--yes"],
    )
    assert first.exit_code == 0, first.output
    runtime = home / "venv" / "bin"
    runtime.mkdir(parents=True)
    (runtime / "happyclaw").write_text("#!/bin/sh\n", encoding="utf-8")
    (home / "bin").mkdir()
    (home / "agents" / "old").mkdir(parents=True)
    (home / "agents" / "old" / "SOUL.md").write_text("gone", encoding="utf-8")

    second = runner.invoke(
        cli,
        [
            "init",
            "--force",
            "--admin-username",
            "bob",
            "--admin-password",
            "TestPass34",
            "--yes",
        ],
    )
    assert second.exit_code == 0, second.output or str(second.exception)
    assert "kept install runtime: bin, venv" in second.output
    assert (runtime / "happyclaw").is_file()
    assert (home / "bin").is_dir()
    assert not (home / "agents" / "old").exists()

    from happyclaw.infra.db.pool import SqlitePool
    from happyclaw.infra.db.repos.users import UserRepo
    from happyclaw.infra.utils.paths import PathLayout

    repo = UserRepo(SqlitePool(PathLayout(home).db))
    assert repo.get_by_username("alice") is None
    assert repo.get_by_username("bob") is not None


def test_init_force_refuses_when_home_is_the_runtime(
    fake_home: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    home = fake_home / ".happyclaw"
    home.mkdir()
    (home / "happyclaw.db").write_text("db", encoding="utf-8")
    monkeypatch.setattr("happyclaw.infra.utils.install_reset.sys.prefix", str(home))
    runner = CliRunner()
    result = runner.invoke(
        cli,
        [
            "init",
            "--force",
            "--admin-username",
            "bob",
            "--admin-password",
            "TestPass34",
            "--yes",
        ],
    )
    assert result.exit_code != 0
    assert "install runtime" in result.output
    assert "install.sh" in result.output
    assert (home / "happyclaw.db").is_file()


def test_init_interactive_password_mismatch(
    fake_home: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    from happyclaw.cli.support import prompts as _prompts

    answers = iter(["alice", "Wonderland1", "OtherPass1", "ignored"])

    def _text(message: str, *, default: str = "") -> str:
        return next(answers)

    def _password(message: str) -> str:
        return next(answers)

    monkeypatch.setattr(_prompts, "text", _text)
    monkeypatch.setattr(_prompts, "password", _password)
    runner = CliRunner()
    result = runner.invoke(cli, ["init"])
    assert result.exit_code != 0
    assert "do not match" in result.output

    from happyclaw.infra.db.pool import SqlitePool
    from happyclaw.infra.db.repos.users import UserRepo
    from happyclaw.infra.utils.paths import PathLayout

    assert (
        UserRepo(SqlitePool(PathLayout(fake_home / ".happyclaw").db)).get_by_username("alice") is None
    )


def test_init_force_resets(fake_home: Path) -> None:
    if os.name == "nt":
        pytest.skip("Windows may lock SQLite during init force reset")
    runner = CliRunner()
    args_a = [
        "init",
        "--admin-username",
        "alice",
        "--admin-password",
        "TestPass12",
        "--yes",
    ]
    args_b = [
        "init",
        "--force",
        "--admin-username",
        "bob",
        "--admin-password",
        "TestPass34",
        "--yes",
    ]
    r1 = runner.invoke(cli, args_a)
    assert r1.exit_code == 0, r1.output or str(r1.exception)
    r2 = runner.invoke(cli, args_b)
    assert r2.exit_code == 0, r2.output or str(r2.exception)

    from happyclaw.infra.db.pool import SqlitePool
    from happyclaw.infra.db.repos.users import UserRepo
    from happyclaw.infra.utils.paths import PathLayout

    paths = PathLayout(fake_home / ".happyclaw")
    repo = UserRepo(SqlitePool(paths.db))
    assert repo.get_by_username("bob") is not None


def test_init_rerun_skips_existing_admin_without_local_db(
    fake_home: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """PostgreSQL-style layout (no ``~/.happyclaw/happyclaw.db``): a rerun must not hit UNIQUE(username).

    Issue #1866: the Docker entrypoint re-invoked ``happyclaw init`` on every restart for
    external-DB backends, and the unconditional admin INSERT crashed with
    ``UniqueViolation`` / ``UNIQUE constraint failed``.
    """
    external = fake_home / "external"
    external.mkdir()
    monkeypatch.setenv("HAPPYCLAW_DATABASE_DRIVER", "sqlite")
    monkeypatch.setenv("HAPPYCLAW_DATABASE_SQLITE_PATH", str(external / "control.db"))
    runner = CliRunner()
    args = [
        "init",
        "--admin-username",
        "happyclaw",
        "--admin-password",
        "TestPass12",
        "--yes",
    ]
    r1 = runner.invoke(cli, args)
    assert r1.exit_code == 0, r1.output
    assert not (fake_home / ".happyclaw" / "happyclaw.db").exists()

    r2 = runner.invoke(cli, args)
    assert r2.exit_code == 0, r2.output or str(r2.exception)
    assert "already exists, skipping" in r2.output

    from happyclaw.infra.db.pool import SqlitePool
    from happyclaw.infra.db.repos.users import UserRepo

    assert UserRepo(SqlitePool(external / "control.db")).count() == 1


def test_init_password_too_short_rejects(fake_home: Path) -> None:
    runner = CliRunner()
    result = runner.invoke(
        cli,
        ["init", "--admin-username", "a", "--admin-password", "abc", "--yes"],
    )
    assert result.exit_code != 0
    assert "password" in result.output.lower()


def test_init_env_vars_supply_credentials(fake_home: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setenv("HAPPYCLAW_ADMIN_USERNAME", "fromenv")
    monkeypatch.setenv("HAPPYCLAW_ADMIN_PASSWORD", "EnvPass12")
    runner = CliRunner()
    result = runner.invoke(cli, ["init", "--yes"])
    assert result.exit_code == 0, result.output

    from happyclaw.infra.db.pool import SqlitePool
    from happyclaw.infra.db.repos.users import UserRepo
    from happyclaw.infra.utils.paths import PathLayout

    paths = PathLayout(fake_home / ".happyclaw")
    repo = UserRepo(SqlitePool(paths.db))
    assert repo.get_by_username("fromenv") is not None
