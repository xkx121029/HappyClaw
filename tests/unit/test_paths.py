"""tests/unit/test_paths.py"""

from __future__ import annotations

from pathlib import Path

from happyclaw.infra.utils.paths import PathLayout


def test_root_paths(tmp_path: Path):
    p = PathLayout(tmp_path / ".octop")
    assert p.root == tmp_path / ".octop"
    assert p.db == tmp_path / ".octop" / "happyclaw.db"
    assert p.logs_dir == tmp_path / ".octop" / "logs"
    assert p.log == tmp_path / ".octop" / "logs" / "happyclaw.log"
    assert p.config == tmp_path / ".octop" / "config.json"
    assert p.wizard_password_file == tmp_path / ".octop" / "happyclaw-login.txt"


def test_log_dir_creation(tmp_path: Path):
    p = PathLayout(tmp_path / ".octop")
    assert not (tmp_path / ".octop" / "logs").exists()
    assert p.ensure_log() == tmp_path / ".octop" / "logs" / "happyclaw.log"
    assert (tmp_path / ".octop" / "logs").is_dir()
    assert p.log == tmp_path / ".octop" / "logs" / "happyclaw.log"


def test_user_dir_uses_username(tmp_path: Path):
    p = PathLayout(tmp_path / ".octop")
    assert p.user_dir("alice") == tmp_path / ".octop" / "users" / "alice"


def test_agent_workspace(tmp_path: Path):
    p = PathLayout(tmp_path / ".octop")
    ws = p.agent_workspace("agent01")
    assert ws == tmp_path / ".octop" / "agents" / "agent01"


def test_ensure_root_creates_dir(tmp_path: Path):
    p = PathLayout(tmp_path / ".octop")
    p.ensure_root()
    assert (tmp_path / ".octop").is_dir()


def test_ensure_agent_workspace(tmp_path: Path):
    p = PathLayout(tmp_path / ".octop")
    # New global path
    out = p.ensure_agent_workspace("a1")
    assert out.is_dir()
    assert out == tmp_path / ".octop" / "agents" / "a1"


def test_backups_dir(tmp_path: Path) -> None:
    p = PathLayout(tmp_path / ".octop")
    assert p.backups_dir == tmp_path / ".octop" / "backups"
    assert p.ensure_backups_dir().is_dir()


def test_knowledge_dir(tmp_path: Path) -> None:
    p = PathLayout(tmp_path / ".octop")
    assert p.knowledge_dir == tmp_path / ".octop" / "knowledge"


def test_path_layout_from_env_defaults_to_dot_happyclaw(monkeypatch) -> None:
    monkeypatch.delenv("HAPPYCLAW_HOME", raising=False)
    monkeypatch.delenv("OCTOP_HOME", raising=False)
    monkeypatch.setattr(
        "happyclaw.infra.utils.paths._migrated_default_home", lambda: Path.home() / ".happyclaw"
    )
    assert PathLayout.from_env().root == Path.home() / ".happyclaw"


def test_path_layout_from_env_honors_happyclaw_home(monkeypatch, tmp_path: Path) -> None:
    monkeypatch.setenv("HAPPYCLAW_HOME", str(tmp_path))
    assert PathLayout.from_env().root == tmp_path


def test_legacy_octop_db_and_login_file_are_migrated(tmp_path: Path) -> None:
    home = tmp_path / "home"
    home.mkdir()
    (home / "octop.db").write_bytes(b"legacy")
    (home / "octop-login.txt").write_text("pw\n", encoding="utf-8")

    p = PathLayout(home)

    assert p.db == home / "happyclaw.db"
    assert (home / "happyclaw.db").exists()
    assert p.wizard_password_file == home / "happyclaw-login.txt"
    assert (home / "happyclaw-login.txt").exists()
