"""Backup integrity check: read-only verify before a restore."""

from __future__ import annotations

import io
import sqlite3
import tarfile
import tempfile
from pathlib import Path
from typing import Any
from unittest.mock import MagicMock

import pytest
from fastapi import FastAPI
from fastapi.testclient import TestClient

from happyclaw.api.deps import current_user, get_server
from happyclaw.api.routers import backup as backup_router
from happyclaw.infra.backup.manifest import MANIFEST_VERSION, BackupManifest
from happyclaw.infra.backup.service import BackupService
from happyclaw.infra.db.migrate import _max_discovered_version
from happyclaw.infra.errors import HappyClawError


class _Paths:
    """Minimal PathLayout stand-in: only the backup store is exercised."""

    def __init__(self, root: Path) -> None:
        self.backups_dir = root

    def backup_file(self, name: str) -> Path:
        return self.backups_dir / name


class _Pool:
    """Only ``dialect`` is read by the schema-compatibility check."""

    def __init__(self, dialect: str = "sqlite") -> None:
        self.dialect = dialect


def _service(tmp_path: Path, dialect: str = "sqlite") -> BackupService:
    return BackupService(
        paths=_Paths(tmp_path),
        db_pool=_Pool(dialect),
        db_config=MagicMock(),
        agent_rows_provider=lambda: [],
        cron_scheduled_provider=lambda: False,
    )


def _add_member(tf: tarfile.TarFile, name: str, data: bytes) -> None:
    info = tarfile.TarInfo(name)
    info.size = len(data)
    tf.addfile(info, io.BytesIO(data))


def _sqlite_bytes() -> bytes:
    """A minimal but real SQLite file — the verify path now runs quick_check."""
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "seed.db"
        conn = sqlite3.connect(path)
        try:
            conn.execute("CREATE TABLE t (id INTEGER PRIMARY KEY)")
            conn.commit()
        finally:
            conn.close()
        return path.read_bytes()


def _write_archive(
    tmp_path: Path,
    *,
    with_manifest: bool = True,
    with_db: bool = True,
    db_bytes: bytes | None = None,
    schema_version: int = 1,
    database_driver: str = "sqlite",
) -> Path:
    path = tmp_path / "happyclaw-backup.tar.gz"
    with tarfile.open(path, "w:gz") as tf:
        if with_manifest:
            manifest = BackupManifest(
                manifest_version=MANIFEST_VERSION,
                happyclaw_version="1.0.0",
                schema_version=schema_version,
                created_at="2026-01-01T00:00:00Z",
                home=str(tmp_path),
                database_driver=database_driver,
            )
            _add_member(tf, "manifest.json", manifest.to_json().encode("utf-8"))
        if with_db:
            _add_member(tf, "db/happyclaw.db", db_bytes or _sqlite_bytes())
    return path


def test_verify_reports_manifest_facts(tmp_path: Path) -> None:
    _write_archive(tmp_path)

    result = _service(tmp_path).verify_backup("happyclaw-backup.tar.gz")

    assert result["ok"] is True
    assert result["errors"] == []
    assert result["manifest_version"] == MANIFEST_VERSION
    assert result["schema_version"] == 1
    assert result["database_driver"] == "sqlite"
    assert result["files"] == 2


def test_verify_flags_missing_manifest(tmp_path: Path) -> None:
    _write_archive(tmp_path, with_manifest=False)

    result = _service(tmp_path).verify_backup("happyclaw-backup.tar.gz")

    assert result["ok"] is False
    assert any("manifest.json" in err for err in result["errors"])


def test_verify_flags_missing_database_member(tmp_path: Path) -> None:
    _write_archive(tmp_path, with_db=False)

    result = _service(tmp_path).verify_backup("happyclaw-backup.tar.gz")

    assert result["ok"] is False
    assert any("database file" in err for err in result["errors"])


def test_verify_flags_corrupt_database_member(tmp_path: Path) -> None:
    """损坏的库必须报 ok=false，而不是等到恢复时才炸在线库。"""
    _write_archive(tmp_path, db_bytes=b"not a sqlite database" * 64)

    result = _service(tmp_path).verify_backup("happyclaw-backup.tar.gz")

    assert result["ok"] is False
    assert any("已损坏" in err for err in result["errors"])


def test_verify_missing_archive_raises_not_found(tmp_path: Path) -> None:
    with pytest.raises(HappyClawError):
        _service(tmp_path).verify_backup("nope.tar.gz")


def test_verify_flags_schema_newer_than_runtime(tmp_path: Path) -> None:
    """结构版本高于本机上限时，恢复必然失败，预检阶段就要拦住。"""
    max_version = _max_discovered_version("sqlite")
    _write_archive(tmp_path, schema_version=max_version + 1)

    result = _service(tmp_path).verify_backup("happyclaw-backup.tar.gz")

    assert result["ok"] is False
    assert any("结构版本" in err for err in result["errors"])


def test_verify_accepts_older_schema_version(tmp_path: Path) -> None:
    """旧结构版本恢复时会自动升级，预检不报错。"""
    _write_archive(tmp_path, schema_version=1)

    result = _service(tmp_path).verify_backup("happyclaw-backup.tar.gz")

    assert result["ok"] is True
    assert result["errors"] == []


def test_verify_skips_schema_check_for_other_driver(tmp_path: Path) -> None:
    """跨引擎恢复会被更早的 driver 检查拒绝，结构版本不应混淆报错。"""
    max_version = _max_discovered_version("sqlite")
    _write_archive(tmp_path, schema_version=max_version + 1, database_driver="postgresql")

    result = _service(tmp_path).verify_backup("happyclaw-backup.tar.gz")

    assert result["ok"] is True, result["errors"]


def test_verify_endpoint_returns_service_payload(monkeypatch: pytest.MonkeyPatch) -> None:
    payload: dict[str, Any] = {"ok": True, "name": "happyclaw-backup.tar.gz", "errors": []}
    calls: list[str] = []

    async def _fake_verify(filename: str) -> dict[str, Any]:
        calls.append(filename)
        return payload

    server = MagicMock()
    service = MagicMock(spec=BackupService)
    service.averify_backup = _fake_verify
    monkeypatch.setattr(backup_router, "build_backup_service", lambda _s: service)

    app = FastAPI()
    app.include_router(backup_router.router, prefix="/api/admin")
    app.dependency_overrides[current_user] = lambda: MagicMock(id=1, username="owner")
    app.dependency_overrides[get_server] = lambda: server

    response = TestClient(app).get(
        "/api/admin/backup/verify", params={"filename": "happyclaw-backup.tar.gz"}
    )

    assert response.status_code == 200, response.text
    assert response.json() == payload
    assert calls == ["happyclaw-backup.tar.gz"]
