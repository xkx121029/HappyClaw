"""Host RPC bridge: attachments, settings and stable refusals."""

from __future__ import annotations

import base64
import json
from pathlib import Path

import pytest

from happyclaw.infra.dsh.compat.host_api import HostBridge, build_host_handler, plugin_data_dir


@pytest.fixture()
def bridge(tmp_path, monkeypatch):
    monkeypatch.setenv("HAPPYCLAW_HOME", str(tmp_path))
    return HostBridge("dsh:demo", record_tool=print)


def test_plugin_data_dir_is_per_plugin(tmp_path, monkeypatch):
    monkeypatch.setenv("HAPPYCLAW_HOME", str(tmp_path))
    one = plugin_data_dir("dsh:one")
    two = plugin_data_dir("dsh:two")
    assert one != two
    assert one.is_dir() and two.is_dir()
    assert "one" in str(one)


def test_save_and_read_attachment(bridge):
    payload = base64.b64encode(b"hello-image").decode()
    saved = bridge.handle("attachments.saveImage", {"data": payload, "mediaType": "image/png"})
    assert saved["ok"] is True
    path = Path(saved["path"])
    assert path.is_file()
    assert path.read_bytes() == b"hello-image"
    assert saved["url"].startswith("/api/dsh-compat/plugin-data/demo/attachments/")

    read = bridge.handle("attachments.readImage", {"ref": saved["url"]})
    assert read["ok"] is True
    assert read["dataUrl"].startswith("data:image/png;base64,")


def test_read_attachment_refuses_escape(bridge, tmp_path):
    outside = tmp_path / "secret.txt"
    outside.write_text("nope", encoding="utf-8")
    result = bridge.handle("attachments.readImage", {"ref": str(outside)})
    assert result == {"ok": False, "code": "HOST_ATTACHMENT_NOT_FOUND"}


def test_attachment_requires_data(bridge):
    result = bridge.handle("attachments.saveImage", {})
    assert result["ok"] is False
    assert result["code"] == "HOST_ATTACHMENT_NO_DATA"


def test_settings_roundtrip(bridge):
    assert bridge.handle("settings.get", {"key": "theme"}) is None
    written = bridge.handle("settings.set", {"key": "theme", "value": "dark"})
    assert written["ok"] is True
    assert bridge.handle("settings.get", {"key": "theme"}) == "dark"
    stored = json.loads((Path(bridge.root) / "settings.json").read_text(encoding="utf-8"))
    assert stored == {"theme": "dark"}


def test_unknown_and_domain_methods_refuse(bridge):
    assert bridge.handle("sessions.list", {})["code"] == "HOST_SESSIONS_UNSUPPORTED"
    assert bridge.handle("agents.list", {})["code"] == "HOST_AGENTS_UNSUPPORTED"
    assert bridge.handle("directory.pick", {})["code"] == "HOST_DIRECTORY_PICKER_UNSUPPORTED"
    assert bridge.handle("mystery.method", {})["code"] == "HOST_API_UNSUPPORTED"


def test_tool_and_prompt_callbacks(tmp_path, monkeypatch):
    monkeypatch.setenv("HAPPYCLAW_HOME", str(tmp_path))
    tools: list[dict] = []
    prompts: list[dict] = []
    handler = build_host_handler(
        "dsh:demo",
        record_tool=tools.append,
        record_prompt=prompts.append,
    )
    assert handler("tools.register", {"name": "demo_ping"})["ok"] is True
    assert handler("prompt.section", {"name": "demo_prompt"})["ok"] is True
    assert tools[0]["name"] == "demo_ping"
    assert prompts[0]["name"] == "demo_prompt"


def test_jobs_route_to_scheduler(tmp_path, monkeypatch):
    monkeypatch.setenv("HAPPYCLAW_HOME", str(tmp_path))

    class FakeScheduler:
        def handle(self, method, params):
            return {"ok": True, "via": "scheduler", "method": method}

    handler = build_host_handler("dsh:demo", scheduler=FakeScheduler())
    result = handler("jobs.register", {"name": "tick", "everyMs": 60_000})
    assert result == {"ok": True, "via": "scheduler", "method": "jobs.register"}
