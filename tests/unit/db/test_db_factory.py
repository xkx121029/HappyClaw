"""tests/unit/test_db_factory.py"""

from __future__ import annotations

import json
import sqlite3
from pathlib import Path

import pytest

from happyclaw.config import load_config
from happyclaw.infra.db.factory import open_database, should_defer_control_plane_db
from happyclaw.infra.utils.paths import PathLayout


def test_legacy_config_without_database_uses_paths_db(tmp_path: Path):
    root = tmp_path / ".happyclaw"
    root.mkdir()
    (root / "config.json").write_text(json.dumps({"port": 9000}))
    paths = PathLayout(root)
    cfg = load_config(paths.config)
    assert cfg.database_in_file is False
    pool = open_database(cfg, paths)
    assert pool.path == paths.db


def test_single_user_never_defers_when_sqlite_file_missing(tmp_path: Path):
    root = tmp_path / ".happyclaw"
    root.mkdir()
    (root / "config.json").write_text(json.dumps({"port": 8088}))
    paths = PathLayout(root)
    cfg = load_config(paths.config)
    assert should_defer_control_plane_db(cfg, paths) is False


def test_should_not_defer_when_sqlite_exists(tmp_path: Path):
    root = tmp_path / ".happyclaw"
    root.mkdir()
    (root / "config.json").write_text(json.dumps({"port": 8088}))
    (root / "happyclaw.db").write_bytes(b"")
    paths = PathLayout(root)
    cfg = load_config(paths.config)
    assert should_defer_control_plane_db(cfg, paths) is False


def test_should_not_defer_when_database_env_set(tmp_path: Path, monkeypatch: pytest.MonkeyPatch):
    root = tmp_path / ".happyclaw"
    root.mkdir()
    (root / "config.json").write_text(json.dumps({"port": 8088}))
    monkeypatch.setenv("HAPPYCLAW_DATABASE_SQLITE_PATH", str(root / "env.db"))
    paths = PathLayout(root)
    cfg = load_config(paths.config)
    assert should_defer_control_plane_db(cfg, paths) is False


def test_should_not_defer_postgresql(tmp_path: Path):
    root = tmp_path / ".happyclaw"
    root.mkdir()
    (root / "config.json").write_text(
        json.dumps(
            {
                "database": {
                    "driver": "postgresql",
                    "host": "localhost",
                    "database": "happyclaw",
                    "user": "happyclaw",
                    "password": "x",
                }
            }
        )
    )
    paths = PathLayout(root)
    cfg = load_config(paths.config)
    assert should_defer_control_plane_db(cfg, paths) is False


def test_sqlite_probe_does_not_create_missing_file(tmp_path: Path):
    from happyclaw.config import DatabaseConfig
    from happyclaw.infra.db.probe import probe_database

    root = tmp_path / ".happyclaw"
    root.mkdir()
    paths = PathLayout(root)
    target = root / "data" / "fresh.db"
    assert not target.exists()
    probe_database(
        DatabaseConfig(driver="sqlite", sqlite_path="data/fresh.db"),
        paths,
    )
    assert not target.exists()
    assert target.parent.is_dir()


def test_config_with_database_section_uses_sqlite_path(tmp_path: Path):
    root = tmp_path / ".happyclaw"
    root.mkdir()
    (root / "config.json").write_text(
        json.dumps({"database": {"driver": "sqlite", "sqlite_path": "data/app.db"}})
    )
    paths = PathLayout(root)
    cfg = load_config(paths.config)
    assert cfg.database_in_file is True
    pool = open_database(cfg, paths)
    assert pool.path == root / "data" / "app.db"


def test_env_sqlite_path_without_database_section(tmp_path: Path, monkeypatch: pytest.MonkeyPatch):
    root = tmp_path / ".happyclaw"
    root.mkdir()
    (root / "config.json").write_text(json.dumps({"port": 8088}))
    monkeypatch.setenv("HAPPYCLAW_DATABASE_SQLITE_PATH", "/tmp/custom-happyclaw.db")
    paths = PathLayout(root)
    cfg = load_config(paths.config)
    assert cfg.database_in_file is False
    pool = open_database(cfg, paths)
    assert pool.path == cfg.database.resolve_sqlite_path(paths.root)


def test_postgresql_returns_postgres_pool(tmp_path: Path, monkeypatch: pytest.MonkeyPatch):
    # Unit test without live server: monkeypatch PostgresPool.__init__ to no-op pool.
    from happyclaw.infra.db import factory as factory_mod
    from happyclaw.infra.db.pool import PostgresPool

    created: dict[str, str] = {}

    class FakePool(PostgresPool):
        def __init__(self, conninfo: str, **kwargs: object) -> None:
            created["conninfo"] = conninfo
            self.dialect = "postgresql"

        def close(self) -> None:
            return None

    monkeypatch.setattr(factory_mod, "PostgresPool", FakePool)

    root = tmp_path / ".happyclaw"
    root.mkdir()
    (root / "config.json").write_text(
        json.dumps(
            {
                "database": {
                    "driver": "postgresql",
                    "host": "localhost",
                    "database": "happyclaw",
                    "user": "happyclaw",
                    "password": "x",
                }
            }
        )
    )
    paths = PathLayout(root)
    cfg = load_config(paths.config)
    pool = open_database(cfg, paths)
    assert pool.dialect == "postgresql"
    assert "happyclaw" in created["conninfo"]


def test_corrupt_sqlite_file_raises_localized_error(tmp_path: Path):
    """A damaged DB must not escape as a raw ``sqlite3.DatabaseError`` traceback."""
    from happyclaw.infra.errors import ErrorCode, HappyClawError

    root = tmp_path / ".happyclaw"
    root.mkdir()
    (root / "config.json").write_text(json.dumps({"port": 8088}))
    db_path = root / "happyclaw.db"
    db_path.write_bytes(b"T64-CORRUPT-NOT-A-SQLITE-DB " * 64)
    paths = PathLayout(root)
    cfg = load_config(paths.config)

    with pytest.raises(HappyClawError) as info:
        open_database(cfg, paths)
    assert info.value.code is ErrorCode.DB_FILE_CORRUPT
    assert str(db_path) in info.value.message
    assert "数据库" in info.value.message or "SQLite" in info.value.message
    # The damaged file is left in place: recovery is the owner's decision.
    assert db_path.exists()


def test_unopenable_sqlite_file_is_not_reported_as_corruption(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
):
    """Permission/lock/disk failures share ``DatabaseError`` but need different advice."""
    from happyclaw.infra.db import factory as factory_mod
    from happyclaw.infra.errors import ErrorCode, HappyClawError

    root = tmp_path / ".happyclaw"
    root.mkdir()
    (root / "config.json").write_text(json.dumps({"port": 8088}))
    paths = PathLayout(root)
    cfg = load_config(paths.config)

    def _cannot_open(_path: object) -> object:
        raise sqlite3.OperationalError("unable to open database file")

    monkeypatch.setattr(factory_mod, "SqlitePool", _cannot_open)

    with pytest.raises(HappyClawError) as info:
        open_database(cfg, paths)
    assert info.value.code is ErrorCode.DB_OPEN_FAILED
    assert "unable to open database file" in info.value.message
    # Must not tell the owner to move a healthy file aside.
    assert "移走" not in info.value.message
