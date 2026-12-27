"""API-level tests for HappyClaw scanning and one-click migration."""

from __future__ import annotations

import asyncio
import json
from pathlib import Path

import pytest
from tests.support.app import happyclaw_client

from happyclaw.infra.db.migrate import run_migrations
from happyclaw.infra.db.pool import SqlitePool
from happyclaw.infra.migration import happyclaw_transfer as transfer


def _make_happyclaw_home(tmp_path: Path) -> Path:
    home = tmp_path / "happyclaw-install"
    home.mkdir(parents=True)
    pool = SqlitePool(home / "happyclaw.db")
    run_migrations(pool)
    workspace = str(home / "agents" / "octo")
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
            "created_at, updated_at) VALUES ('p1', 'openai', 'http://llm.local/v1', "
            "'sk-test', '[]', 1, 1, 1)"
        )
        conn.execute(
            "INSERT INTO agents(agent_id, user_id, name, enabled, config_json, created_at, "
            "updated_at) VALUES ('octo', 1, 'Octo Expert', 1, ?, 1, 1)",
            (json.dumps({"workspace_dir": workspace}),),
        )
        conn.execute(
            "INSERT INTO threads(thread_id, agent_id, user_id, channel_type, session_key, "
            "title, last_active, created_at, artifacts) VALUES "
            "('thr_1', 'octo', 1, 'dashboard', 'octo:dashboard:1:thr_1', '旧对话', 10, 10, '[]')"
        )
        conn.execute(
            "INSERT INTO thread_messages(thread_id, seq, message_id, role, message_json, "
            "created_at) VALUES ('thr_1', 0, 'm1', 'user', '{\"role\":\"user\",\"text\":\"hi\"}', 10)"
        )
    pool.close()
    (home / "agents" / "octo").mkdir(parents=True, exist_ok=True)
    (home / "agents" / "octo" / "SOUL.md").write_text("happyclaw persona", encoding="utf-8")
    (home / "config.json").write_text(
        '{"database": {"driver": "sqlite", "sqlite_path": "happyclaw.db"}}', encoding="utf-8"
    )
    return home


@pytest.fixture
def happyclaw_home(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Path:
    home = _make_happyclaw_home(tmp_path)
    monkeypatch.setattr(transfer, "default_local_candidates", lambda: [home])
    monkeypatch.setattr(transfer, "scan_docker_sources", lambda target_home, workdir: ([], []))
    return home


async def test_scan_preview_and_one_click_migration(
    tmp_happyclaw_home: Path, happyclaw_home: Path
) -> None:
    async with happyclaw_client(tmp_happyclaw_home) as (client, _server):
        scan = await client.get("/api/migration/happyclaw/sources")
        assert scan.status_code == 200, scan.text
        payload = scan.json()
        assert payload["warnings"] == []
        assert len(payload["sources"]) == 1
        source = payload["sources"][0]
        assert source["kind"] == "local"
        assert source["stats"]["agents"] == 1
        assert source["stats"]["threads"] == 1
        assert source["stats"]["thread_messages"] == 1
        source_id = source["id"]

        detail = await client.get(f"/api/migration/happyclaw/sources/{source_id}")
        assert detail.status_code == 200, detail.text
        assert detail.json()["replaces_target"] is True
        assert {item["name"] for item in detail.json()["assets"]} == {"agents"}

        started = await client.post("/api/migration/happyclaw/jobs", json={"source_id": source_id})
        assert started.status_code == 200, started.text
        job_id = started.json()["job_id"]

        job: dict = {}
        for _ in range(120):
            polled = await client.get(f"/api/migration/happyclaw/jobs/{job_id}")
            assert polled.status_code == 200, polled.text
            job = polled.json()
            if job["status"] in ("succeeded", "failed"):
                break
            await asyncio.sleep(0.25)
        assert job["status"] == "succeeded", job
        assert job["progress"] == 100
        assert job["result"]["stats"]["agents"] == 1
        assert job["result"]["stats"]["thread_messages"] == 1
        assert Path(job["result"]["backup_dir"]).is_dir()
        assert (tmp_happyclaw_home / "agents" / "octo" / "SOUL.md").read_text(
            encoding="utf-8"
        ) == "happyclaw persona"

        # The migrated state is visible through the normal API without restart.
        agents = await client.get("/api/agents")
        assert agents.status_code == 200, agents.text
        assert any(row.get("agent_id") == "octo" for row in agents.json())

        listed = await client.get("/api/migration/happyclaw/jobs")
        assert listed.status_code == 200
        assert any(item["job_id"] == job_id for item in listed.json())


async def test_unknown_source_and_job_return_404(
    tmp_happyclaw_home: Path, happyclaw_home: Path
) -> None:
    async with happyclaw_client(tmp_happyclaw_home) as (client, _server):
        assert (await client.get("/api/migration/happyclaw/sources/nope")).status_code == 404
        assert (await client.get("/api/migration/happyclaw/jobs/nope")).status_code == 404
        assert (
            await client.post("/api/migration/happyclaw/jobs", json={"source_id": "nope"})
        ).status_code == 404
