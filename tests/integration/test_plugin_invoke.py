"""Integration tests for the plugin page tool-invocation endpoint."""

from __future__ import annotations

import io
import zipfile
from pathlib import Path
from typing import Any

MANIFEST = """\
id: invoke-echo
version: 0.0.1
name: Invoke Echo
description: invoke endpoint fixture
icon: icon.svg
kind: tool
entry: main.py
ui:
  entry: ui/dist/index.js
  invoke:
    tools:
      - echo_message
    timeout_seconds: 15
"""

MAIN = """\
def echo_message(message: str) -> str:
    return '{"echo": "' + message + '"}'

def setup(ctx):
    ctx.tool("echo_message", echo_message, description="echo a message")
"""


def _invoke_zip() -> bytes:
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as zf:
        zf.writestr("invoke-echo/plugin.yaml", MANIFEST)
        zf.writestr("invoke-echo/main.py", MAIN)
        zf.writestr("invoke-echo/ui/dist/index.js", "export function setup() {}\n")
        zf.writestr(
            "invoke-echo/icon.svg",
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"></svg>',
        )
    return buf.getvalue()


def _files() -> dict[str, tuple[str, bytes, str]]:
    return {"file": ("invoke-echo.zip", _invoke_zip(), "application/zip")}


async def test_invoke_returns_tool_payload(env: Any) -> None:
    client, _srv, auth = env
    installed = await client.post("/api/plugins/upload", files=_files(), headers=auth)
    assert installed.status_code == 200, installed.text

    r = await client.post(
        "/api/plugins/invoke-echo/tools/echo_message",
        json={"message": "hi"},
        headers=auth,
    )
    assert r.status_code == 200, r.text
    body = r.json()
    assert body["ok"] is True
    assert body["data"] == '{"echo": "hi"}'
    assert isinstance(body["duration_ms"], int)


async def test_invoke_rejects_tool_outside_allow_list(env: Any) -> None:
    client, _srv, auth = env
    assert (await client.post("/api/plugins/upload", files=_files(), headers=auth)).status_code == 200

    r = await client.post(
        "/api/plugins/invoke-echo/tools/not_allowed",
        json={},
        headers=auth,
    )
    assert r.status_code == 403, r.text
    assert r.json()["error"]["details"]["code"] == "PLUGIN_INVOKE_TOOL_DENIED"


async def test_invoke_reports_bad_arguments(env: Any) -> None:
    client, _srv, auth = env
    assert (await client.post("/api/plugins/upload", files=_files(), headers=auth)).status_code == 200

    r = await client.post(
        "/api/plugins/invoke-echo/tools/echo_message",
        json={},
        headers=auth,
    )
    assert r.status_code == 400, r.text


async def test_invoke_denied_when_manifest_has_no_invoke_block(env: Any) -> None:
    client, _srv, auth = env
    fixture = Path(__file__).resolve().parents[1] / "fixtures" / "plugins" / "echo-tool"
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as zf:
        for path in fixture.rglob("*"):
            if path.is_file():
                zf.write(path, arcname=f"echo-tool/{path.relative_to(fixture).as_posix()}")
    assert (
        await client.post(
            "/api/plugins/upload",
            files={"file": ("echo-tool.zip", buf.getvalue(), "application/zip")},
            headers=auth,
        )
    ).status_code == 200

    r = await client.post(
        "/api/plugins/echo-tool/tools/echo_message",
        json={"message": "hi"},
        headers=auth,
    )
    assert r.status_code == 403, r.text
    assert r.json()["error"]["details"]["code"] == "PLUGIN_INVOKE_TOOL_DENIED"


async def test_invoke_unknown_plugin_is_404(env: Any) -> None:
    client, _srv, auth = env
    r = await client.post(
        "/api/plugins/does-not-exist/tools/x",
        json={},
        headers=auth,
    )
    assert r.status_code == 404, r.text
