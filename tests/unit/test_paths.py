"""tests/unit/test_paths.py"""

from __future__ import annotations

from pathlib import Path

from happyclaw.infra.utils.paths import PathLayout


def test_root_paths(tmp_path: Path):
    p = PathLayout(tmp_path / ".happyclaw")
    assert p.root == tmp_path / ".happyclaw"
    assert p.db == tmp_path / ".happyclaw" / "happyclaw.db"
    assert p.logs_dir == tmp_path / ".happyclaw" / "logs"
    assert p.log == tmp_path / ".happyclaw" / "logs" / "happyclaw.log"
    assert p.config == tmp_path / ".happyclaw" / "config.json"
    assert p.wizard_password_file == tmp_path / ".happyclaw" / "happyclaw-login.txt"


def test_log_dir_creation(tmp_path: Path):
    p = PathLayout(tmp_path / ".happyclaw")
    assert not (tmp_path / ".happyclaw" / "logs").exists()
    assert p.ensure_log() == tmp_path / ".happyclaw" / "logs" / "happyclaw.log"
    assert (tmp_path / ".happyclaw" / "logs").is_dir()
    assert p.log == tmp_path / ".happyclaw" / "logs" / "happyclaw.log"


def test_user_dir_uses_username(tmp_path: Path):
    p = PathLayout(tmp_path / ".happyclaw")
    assert p.user_dir("alice") == tmp_path / ".happyclaw" / "users" / "alice"


def test_agent_workspace(tmp_path: Path):
    p = PathLayout(tmp_path / ".happyclaw")
    ws = p.agent_workspace("agent01")
    assert ws == tmp_path / ".happyclaw" / "agents" / "agent01"


def test_ensure_root_creates_dir(tmp_path: Path):
    p = PathLayout(tmp_path / ".happyclaw")
    p.ensure_root()
    assert (tmp_path / ".happyclaw").is_dir()


def test_ensure_agent_workspace(tmp_path: Path):
    p = PathLayout(tmp_path / ".happyclaw")
    # New global path
    out = p.ensure_agent_workspace("a1")
    assert out.is_dir()
    assert out == tmp_path / ".happyclaw" / "agents" / "a1"


def test_backups_dir(tmp_path: Path) -> None:
    p = PathLayout(tmp_path / ".happyclaw")
    assert p.backups_dir == tmp_path / ".happyclaw" / "backups"
    assert p.ensure_backups_dir().is_dir()


def test_knowledge_dir(tmp_path: Path) -> None:
    p = PathLayout(tmp_path / ".happyclaw")
    assert p.knowledge_dir == tmp_path / ".happyclaw" / "knowledge"


def test_path_layout_from_env_defaults_to_dot_happyclaw(monkeypatch) -> None:
    monkeypatch.delenv("HAPPYCLAW_HOME", raising=False)
    monkeypatch.delenv("HAPPYCLAW_HOME", raising=False)
    monkeypatch.setattr(
        "happyclaw.infra.utils.paths._migrated_default_home", lambda: Path.home() / ".happyclaw"
    )
    assert PathLayout.from_env().root == Path.home() / ".happyclaw"


def test_path_layout_from_env_honors_happyclaw_home(monkeypatch, tmp_path: Path) -> None:
    monkeypatch.setenv("HAPPYCLAW_HOME", str(tmp_path))
    assert PathLayout.from_env().root == tmp_path


def test_legacy_happyclaw_db_and_login_file_are_migrated(tmp_path: Path) -> None:
    home = tmp_path / "home"
    home.mkdir()
    (home / "happyclaw.db").write_bytes(b"legacy")
    (home / "happyclaw-login.txt").write_text("pw\n", encoding="utf-8")

    p = PathLayout(home)

    assert p.db == home / "happyclaw.db"
    assert (home / "happyclaw.db").exists()
    assert p.wizard_password_file == home / "happyclaw-login.txt"
    assert (home / "happyclaw-login.txt").exists()
