"""End-to-end checks for the bilibili-tool plugin package."""

from __future__ import annotations

import io
import json
import sys
import zipfile
from pathlib import Path
from typing import Any

import pytest

PLUGIN_DIR = Path(__file__).resolve().parents[2] / "plugins" / "bilibili-tool"
SKIP = {"rust", "target", "__pycache__"}


def _zip() -> bytes:
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        for path in sorted(PLUGIN_DIR.rglob("*")):
            if not path.is_file():
                continue
            rel = path.relative_to(PLUGIN_DIR)
            if any(part in SKIP for part in rel.parts) or path.suffix == ".pyc":
                continue
            zf.write(path, arcname=f"bilibili-tool/{rel.as_posix()}")
    return buf.getvalue()


async def _install(client: Any, auth: dict[str, str]) -> None:
    response = await client.post(
        "/api/plugins/upload",
        files={"file": ("bilibili-tool.zip", _zip(), "application/zip")},
        headers=auth,
    )
    assert response.status_code == 200, response.text


async def test_plugin_exposes_sidebar_section_and_pages(env: Any) -> None:
    client, _srv, auth = env
    await _install(client, auth)

    listing = await client.get("/api/plugins", headers=auth)
    assert listing.status_code == 200, listing.text
    rows = listing.json()
    row = next(item for item in rows if item["id"] == "bilibili-tool")
    ui = row["ui"]
    assert ui["nav"]["id"] == "bilibili"
    assert ui["nav"]["supported"] is True
    assert [page["id"] for page in ui["pages"]] == [
        "workbench",
        "social",
        "interactions",
        "autoloop",
        "reports",
        "publish",
        "account",
    ]
    assert all(page["supported"] for page in ui["pages"])
    assert "bili_search" in ui["invoke"]["tools"]
    assert "bili_loop_start" in ui["invoke"]["tools"]

    script = await client.get("/api/plugins/bilibili-tool/ui/dist/index.js", headers=auth)
    assert script.status_code == 200
    assert "export function setup" in script.text


async def test_plugin_data_endpoint_rejects_unknown_files(env: Any) -> None:
    client, _srv, auth = env
    await _install(client, auth)
    response = await client.get(
        "/api/plugins/bilibili-tool/data/reports/missing.md", headers=auth
    )
    assert response.status_code == 404


async def test_plugin_data_endpoint_serves_report_files(env: Any) -> None:
    client, srv, auth = env
    await _install(client, auth)
    reports = srv.plugin_manager.plugin_data_dir("bilibili-tool") / "reports"
    reports.mkdir(parents=True, exist_ok=True)
    (reports / "2026-01-01.md").write_text("# hello\n", encoding="utf-8")

    response = await client.get(
        "/api/plugins/bilibili-tool/data/reports/2026-01-01.md", headers=auth
    )
    assert response.status_code == 200, response.text
    assert response.text.strip() == "# hello"

    escaped = await client.get(
        "/api/plugins/bilibili-tool/data/..%2Fcredentials.json", headers=auth
    )
    assert escaped.status_code == 404


@pytest.mark.skipif(sys.platform != "win32", reason="package ships a Windows binary")
async def test_doctor_invocation_reaches_the_rust_cli(env: Any) -> None:
    client, _srv, auth = env
    await _install(client, auth)
    response = await client.post(
        "/api/plugins/bilibili-tool/tools/bili_doctor",
        json={},
        headers=auth,
    )
    assert response.status_code == 200, response.text
    body = response.json()
    assert body["ok"] is True, body
    assert "data_dir" in body["data"]


@pytest.mark.skipif(sys.platform != "win32", reason="package ships a Windows binary")
async def test_loop_status_exposes_runner_and_start_requires_login(env: Any) -> None:
    client, _srv, auth = env
    await _install(client, auth)
    status = await client.post(
        "/api/plugins/bilibili-tool/tools/bili_loop_status",
        json={},
        headers=auth,
    )
    assert status.status_code == 200, status.text
    body = status.json()
    assert body["ok"] is True, body
    data = json.loads(body["data"])
    assert data["runner"]["running"] is False
    assert data["config"]["enabled"] is False

    started = await client.post(
        "/api/plugins/bilibili-tool/tools/bili_loop_start",
        json={},
        headers=auth,
    )
    assert started.status_code >= 400 or started.json().get("ok") is False
