"""End-to-end checks for the bilibili-tool plugin package."""

from __future__ import annotations

import io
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
    assert "bili_loop_run" in ui["invoke"]["tools"]

    script = await client.get("/api/plugins/bilibili-tool/ui/dist/index.js", headers=auth)
    assert script.status_code == 200
    assert "export function setup" in script.text


