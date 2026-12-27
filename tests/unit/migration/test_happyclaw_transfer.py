"""Unit tests for local/Docker HappyClaw discovery and the migration engine."""

from __future__ import annotations

import json
import sqlite3
from pathlib import Path

import pytest

from happyclaw.infra.db.migrate import run_migrations
from happyclaw.infra.db.pool import SqlitePool
from happyclaw.infra.migration import happyclaw_transfer as transfer


@pytest.fixture(autouse=True)
def _isolate_scan_roots(monkeypatch: pytest.MonkeyPatch) -> None:
    """Never let tests discover the developer's real ``~/.happyclaw``."""
    monkeypatch.setattr(transfer, "default_local_candidates", lambda: [])


def _make_happyclaw_home(
    tmp_path: Path,
    *,
    name: str = ".happyclaw",
    agent_id: str = "main",
    agent_name: str = "Octo Expert",
    threads: int = 2,
    messages_per_thread: int = 2,
    provider: str = "octo-provider",
) -> Path:
    """Create an HappyClaw-shaped home: happyclaw.db + config.json + asset files."""
    home = tmp_path / name
    home.mkdir(parents=True, exist_ok=True)
    pool = SqlitePool(home / "happyclaw.db")
    run_migrations(pool)
    workspace = str(home / "agents" / agent_id)
    with pool.transaction() as conn:
        conn.execute(
            "INSERT INTO users(id, username, password_hash, role, disabled, created_at) "
            "VALUES (1, 'owner', 'x', 'admin', 0, 1)"
        )
        conn.execute(
            "INSERT INTO local_owner(user_id, adopted_at, source) VALUES (1, 1, 'adopted')"
        )
        conn.execute(
            "INSERT INTO providers(name, kind, base_url, api_key, models_json, enabled, "
            "created_at, updated_at) VALUES (?, 'openai', 'http://llm.example/v1', "
            "'sk-octo', '[]', 1, 1, 1)",
            (provider,),
        )
        conn.execute(
            "INSERT INTO agents(agent_id, user_id, name, enabled, config_json, created_at, "
            "updated_at) VALUES (?, 1, ?, 1, ?, 1, 1)",
            (agent_id, agent_name, json.dumps({"workspace_dir": workspace})),
        )
        for index in range(threads):
            thread_id = f"thr_{index}"
            conn.execute(
                "INSERT INTO threads(thread_id, agent_id, user_id, channel_type, session_key, "
                "title, last_active, created_at, artifacts, workspace_dir) VALUES "
                "(?, ?, 1, 'dashboard', ?, ?, 10, 10, ?, ?)",
                (
                    thread_id,
                    agent_id,
                    f"{agent_id}:dashboard:1:{thread_id}",
                    f"chat {index}",
                    json.dumps([{"path": f"{workspace}/generated/out.html"}]),
                    str(home / "sessions" / thread_id),
                ),
            )
            for seq in range(messages_per_thread):
                conn.execute(
                    "INSERT INTO thread_messages(thread_id, seq, message_id, role, "
                    "message_json, created_at) VALUES (?, ?, ?, 'user', ?, 10)",
                    (thread_id, seq, f"m{index}-{seq}", json.dumps({"role": "user", "text": "hi"})),
                )
    pool.close()
    agent_dir = home / "agents" / agent_id
    agent_dir.mkdir(parents=True, exist_ok=True)
    (agent_dir / "SOUL.md").write_text("happyclaw soul", encoding="utf-8")
    (home / "knowledge").mkdir(exist_ok=True)
    (home / "knowledge" / "doc.md").write_text("happyclaw knowledge", encoding="utf-8")
    (home / "config.json").write_text(
        json.dumps(
            {
                "port": 8088,
                "database": {"driver": "sqlite", "sqlite_path": "happyclaw.db"},
            }
        ),
        encoding="utf-8",
    )
    return home


def _make_target_home(tmp_path: Path, name: str = "target-happyclaw") -> Path:
    home = tmp_path / name
    home.mkdir(parents=True, exist_ok=True)
    pool = SqlitePool(home / "happyclaw.db")
    run_migrations(pool)
    with pool.transaction() as conn:
        conn.execute(
            "INSERT INTO users(id, username, password_hash, role, disabled, created_at) "
            "VALUES (1, 'local-owner', 'x', 'admin', 0, 1)"
        )
        conn.execute(
            "INSERT INTO local_owner(user_id, adopted_at, source) VALUES (1, 1, 'boot')"
        )
        conn.execute(
            "INSERT INTO agents(agent_id, user_id, name, enabled, config_json, created_at, "
            "updated_at) VALUES ('main', 1, 'HappyClaw default', 1, '{}', 1, 1)"
        )
    pool.close()
    (home / "config.json").write_text('{"port": 8088}', encoding="utf-8")
    return home


def test_scan_local_sources_reads_stats_and_ignores_non_happyclaw(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    happyclaw_home = _make_happyclaw_home(tmp_path)
    plain = tmp_path / "plain-dir"
    plain.mkdir()
    (plain / "readme.txt").write_text("not happyclaw", encoding="utf-8")
    target = _make_target_home(tmp_path)
    monkeypatch.setattr(transfer, "default_local_candidates", lambda: [happyclaw_home])

    sources = transfer.scan_local_sources(target, extra_paths=[plain, target])

    assert [source.home for source in sources] == [str(happyclaw_home.resolve())]
    source = sources[0]
    assert source.kind == "local"
    assert source.readable is True
    assert source.is_target is False
    assert source.stats["agents"] == 1
    assert source.stats["threads"] == 2
    assert source.stats["thread_messages"] == 4
    assert source.stats["providers"] == 1
    assert source.agents == [{"agent_id": "main", "name": "Octo Expert"}]
    assert source.providers == [
        {"name": "octo-provider", "kind": "openai", "base_url": "http://llm.example/v1"}
    ]
    assert source.size_bytes > 0


def test_scan_happyclaw_sources_registry_and_detail(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    happyclaw_home = _make_happyclaw_home(tmp_path)
    target = _make_target_home(tmp_path)
    monkeypatch.setattr(transfer, "default_local_candidates", lambda: [happyclaw_home])

    result = transfer.scan_happyclaw_sources(target_home=target, include_docker=False)

    assert len(result["sources"]) == 1
    assert result["warnings"] == []
    source_id = result["sources"][0]["id"]
    assert result["target"]["home"] == str(target.resolve())
    assert result["target"]["agents"] == 1
    resolved = transfer.resolve_happyclaw_source(source_id, target_home=target)
    assert resolved is not None
    detail = transfer.build_source_detail(resolved, target_home=target)
    assert detail["replaces_target"] is True
    assert detail["backup"] is True
    assert {item["name"] for item in detail["assets"]} == {"agents", "knowledge"}


def _fake_docker_inspect(
    *,
    cid: str = "abc123def456",
    name: str = "happyclaw-1",
    image: str = "happyclaw:latest",
    mounts: list[dict[str, str]] | None = None,
    env: list[str] | None = None,
) -> str:
    payload = [
        {
            "Id": cid,
            "Name": f"/{name}",
            "Config": {
                "Image": image,
                "Env": env or ["HOME=/data", "HAPPYCLAW_HOME=/data/.happyclaw"],
                "Labels": {},
            },
            "State": {"Status": "running"},
            "Mounts": mounts or [],
        }
    ]
    return json.dumps(payload)


def test_docker_scan_detects_bind_mounted_happyclaw_container(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    host_home = _make_happyclaw_home(tmp_path, name="happyclaw-data")
    target = _make_target_home(tmp_path)
    workdir = tmp_path / "work"
    workdir.mkdir()
    calls: list[list[str]] = []

    def fake_docker(args: list[str], *, timeout: int = 10) -> transfer._DockerResult:
        calls.append(args)
        if args[0] == "ps":
            return transfer._DockerResult(0, json.dumps({"ID": "abc123def456"}) + "\n", "")
        if args[0] == "inspect":
            return transfer._DockerResult(
                0,
                _fake_docker_inspect(
                    mounts=[
                        {
                            "Type": "bind",
                            "Source": str(host_home),
                            "Destination": "/data/.happyclaw",
                            "Name": "",
                        }
                    ]
                ),
                "",
            )
        return transfer._DockerResult(1, "", "unexpected docker call")

    monkeypatch.setattr(transfer, "_run_docker", fake_docker)

    sources, warnings = transfer.scan_docker_sources(target, workdir=workdir)

    assert warnings == []
    assert len(sources) == 1
    source = sources[0]
    assert source.kind == "docker"
    assert source.home == str(host_home.resolve())
    assert source.data_dir == "/data/.happyclaw"
    assert source.container == {
        "id": "abc123def456",
        "name": "happyclaw-1",
        "image": "happyclaw:latest",
        "status": "running",
    }
    assert source.stats["agents"] == 1
    assert source.stats["thread_messages"] == 4
    assert calls[0][0] == "ps"
    assert calls[1][0] == "inspect"


def test_docker_scan_probes_named_volume_with_docker_cp(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    host_fixture = _make_happyclaw_home(tmp_path, name="volume-fixture")
    target = _make_target_home(tmp_path)
    workdir = tmp_path / "work"
    workdir.mkdir()

    def fake_docker(args: list[str], *, timeout: int = 10) -> transfer._DockerResult:
        if args[0] == "ps":
            return transfer._DockerResult(0, json.dumps({"ID": "abc123def456"}) + "\n", "")
        if args[0] == "inspect":
            return transfer._DockerResult(
                0,
                _fake_docker_inspect(
                    mounts=[
                        {
                            "Type": "volume",
                            "Name": "happyclaw-data",
                            "Source": "/var/lib/docker/volumes/happyclaw-data/_data",
                            "Destination": "/data/.happyclaw",
                        }
                    ]
                ),
                "",
            )
        if args[0] == "volume":
            return transfer._DockerResult(1, "", "no such volume")
        if args[0] == "cp":
            # "abc123def456:/data/.happyclaw/<name>" -> <dest>
            container_path = args[1].split(":", 1)[1]
            name = container_path.rsplit("/", 1)[-1]
            src = host_fixture / name
            if not src.is_file():
                return transfer._DockerResult(1, "", "not found")
            dest = Path(args[2])
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(src.read_bytes())
            return transfer._DockerResult(0, "", "")
        return transfer._DockerResult(1, "", "unexpected")

    monkeypatch.setattr(transfer, "_run_docker", fake_docker)

    sources, warnings = transfer.scan_docker_sources(target, workdir=workdir)

    assert warnings == []
    assert len(sources) == 1
    source = sources[0]
    assert source.kind == "docker"
    assert source.home == ""
    assert source.data_dir == "/data/.happyclaw"
    assert source.stats["agents"] == 1
    assert source.agents == [{"agent_id": "main", "name": "Octo Expert"}]


def test_docker_scan_reports_unavailable_daemon(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    target = _make_target_home(tmp_path)
    workdir = tmp_path / "work"
    workdir.mkdir()
    monkeypatch.setattr(
        transfer,
        "_run_docker",
        lambda args, timeout=10: transfer._DockerResult(1, "", "cannot connect to docker API"),
    )

    sources, warnings = transfer.scan_docker_sources(target, workdir=workdir)

    assert sources == []
    assert warnings == [{"code": "docker_unavailable", "detail": "cannot connect to docker API"}]


def test_migrate_replaces_database_files_and_rewrites_paths(tmp_path: Path) -> None:
    source_home = _make_happyclaw_home(tmp_path)
    target = _make_target_home(tmp_path)
    source = transfer._build_local_source(source_home, target_home=target)
    assert source is not None
    pool = SqlitePool(target / "happyclaw.db")
    stages: list[str] = []
    try:
        result = transfer.migrate_happyclaw_source(
            source,
            target_home=target,
            target_db=pool,
            target_db_path=target / "happyclaw.db",
            progress=lambda stage, _msg, _pct: stages.append(stage),
        )

        assert result["stats"]["agents"] == 1
        assert result["stats"]["threads"] == 2
        assert result["stats"]["thread_messages"] == 4
        assert result["stats"]["providers"] == 1
        assert result["paths_rewritten"] >= 2
        assert stages[0] == "validate"
        assert stages[-1] == "verify"

        with pool.connect() as conn:
            names = [row[0] for row in conn.execute("SELECT name FROM agents")]
            assert names == ["Octo Expert"]
            owner = conn.execute("SELECT user_id FROM local_owner").fetchone()
            assert owner[0] == 1
            provider = conn.execute(
                "SELECT name, base_url, api_key FROM providers"
            ).fetchone()
            assert tuple(provider) == ("octo-provider", "http://llm.example/v1", "sk-octo")
            config_json = conn.execute("SELECT config_json FROM agents").fetchone()[0]
            assert str(source_home) not in config_json
            assert str(source_home.resolve()) not in config_json
            escaped_target = str(target.resolve()).replace("\\", "\\\\")
            assert escaped_target in config_json
            workspace_dir = conn.execute("SELECT workspace_dir FROM threads LIMIT 1").fetchone()[0]
            assert workspace_dir.startswith(str(target.resolve()))
            assert str(source_home) not in workspace_dir
            assert conn.execute("PRAGMA integrity_check").fetchone()[0] == "ok"

        assert (target / "agents" / "main" / "SOUL.md").read_text(encoding="utf-8") == "happyclaw soul"
        assert (target / "knowledge" / "doc.md").read_text(encoding="utf-8") == "happyclaw knowledge"

        backup_dir = Path(result["backup_dir"])
        assert backup_dir.parent == target.resolve() / transfer.BACKUP_ROOT_NAME
        assert (backup_dir / "happyclaw.db").is_file()
        assert (backup_dir / "manifest.json").is_file()
        backup_conn = sqlite3.connect(str(backup_dir / "happyclaw.db"))
        try:
            assert backup_conn.execute("SELECT name FROM agents").fetchone()[0] == (
                "HappyClaw default"
            )
        finally:
            backup_conn.close()
        # The source is only read, never modified.
        assert (source_home / "happyclaw.db").is_file()
        assert (source_home / "agents" / "main" / "SOUL.md").is_file()
    finally:
        pool.close()


def test_migrate_is_repeatable_and_creates_distinct_backups(tmp_path: Path) -> None:
    source_home = _make_happyclaw_home(tmp_path)
    target = _make_target_home(tmp_path)
    source = transfer._build_local_source(source_home, target_home=target)
    assert source is not None
    pool = SqlitePool(target / "happyclaw.db")
    try:
        first = transfer.migrate_happyclaw_source(
            source, target_home=target, target_db=pool, target_db_path=target / "happyclaw.db"
        )
        second = transfer.migrate_happyclaw_source(
            source, target_home=target, target_db=pool, target_db_path=target / "happyclaw.db"
        )
        assert first["backup_dir"] != second["backup_dir"]
        assert Path(second["backup_dir"]).is_dir()
        assert second["stats"]["agents"] == 1
        assert second["stats"]["thread_messages"] == 4
        backups = list((target / transfer.BACKUP_ROOT_NAME).iterdir())
        assert len(backups) == 2
    finally:
        pool.close()


def test_migrate_rejects_same_home_and_postgres_source(tmp_path: Path) -> None:
    home = _make_happyclaw_home(tmp_path)
    pool = SqlitePool(tmp_path / "unused.db")
    run_migrations(pool)
    try:
        same = transfer.HappyClawSource(
            id="local-same",
            kind="local",
            label="same",
            data_dir=str(home),
            home=str(home),
        )
        with pytest.raises(transfer.HappyClawMigrationError) as excinfo:
            transfer.migrate_happyclaw_source(
                same,
                target_home=home,
                target_db=pool,
                target_db_path=tmp_path / "unused.db",
            )
        assert excinfo.value.code == "same_as_target"

        pg = transfer.HappyClawSource(
            id="local-pg",
            kind="local",
            label="pg",
            data_dir="/srv/happyclaw",
            home=str(tmp_path / "other"),
            warnings=["postgres_source"],
        )
        with pytest.raises(transfer.HappyClawMigrationError) as excinfo:
            transfer.migrate_happyclaw_source(
                pg,
                target_home=tmp_path / "target",
                target_db=pool,
                target_db_path=tmp_path / "unused.db",
            )
        assert excinfo.value.code == "postgres_unsupported"
    finally:
        pool.close()
