"""Unit tests for the bilibili-tool plugin (manifest + Rust CLI adapter)."""

from __future__ import annotations

import asyncio
import importlib.util
import json
import subprocess
import sys
from pathlib import Path
from types import SimpleNamespace
from typing import Any

import pytest
from happyclaw_harness.plugins import PluginRegistry, load_plugin_dir

from happyclaw.infra.agents.plugins.metadata import parse_plugin_ui_meta

PLUGIN_DIR = Path(__file__).resolve().parents[3] / "plugins" / "bilibili-tool"

EXPECTED_TOOLS = {
    "bili_auth_status",
    "bili_auth_qr",
    "bili_auth_poll",
    "bili_auth_logout",
    "bili_search",
    "bili_video",
    "bili_subtitle",
    "bili_playurl",
    "bili_danmaku",
    "bili_comments",
    "bili_interact",
    "bili_upload_stage",
    "bili_upload_commit",
    "bili_frames",
    "bili_daily_digest",
    "bili_reports_list",
    "bili_doctor",
}


@pytest.fixture(autouse=True)
def _reset_registry() -> None:
    PluginRegistry.reset()
    yield
    PluginRegistry.reset()


@pytest.fixture()
def module(monkeypatch: pytest.MonkeyPatch) -> Any:
    spec = importlib.util.spec_from_file_location(
        "bilibili_tool_main", PLUGIN_DIR / "main.py"
    )
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    sys.modules["bilibili_tool_main"] = mod
    spec.loader.exec_module(mod)
    return mod


def _fake_run(returncode: int = 0, stdout: str = "{}", stderr: str = "") -> Any:
    return SimpleNamespace(returncode=returncode, stdout=stdout, stderr=stderr)


def test_manifest_declares_sidebar_pages_and_invoke_tools() -> None:
    ui = parse_plugin_ui_meta(PLUGIN_DIR)
    assert ui is not None
    assert ui["nav"]["id"] == "bilibili"
    assert [page["id"] for page in ui["pages"]] == [
        "workbench",
        "reports",
        "interactions",
        "publish",
        "account",
    ]
    assert set(ui["invoke"]["tools"]) == EXPECTED_TOOLS
    assert ui["invoke"]["timeout_seconds"] == 600


def test_plugin_loads_and_registers_all_tools() -> None:
    loaded = load_plugin_dir(PLUGIN_DIR, install_deps=False)
    assert loaded.manifest.id == "bilibili-tool"
    assert {tool.name for tool in loaded.tools} == EXPECTED_TOOLS


def test_binary_missing_raises_actionable_error(
    module: Any, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.delenv("HAPPYCLAW_BILI_BIN", raising=False)
    monkeypatch.setattr(module, "_PLUGIN_DIR", tmp_path)
    monkeypatch.setattr(module.shutil, "which", lambda _name: None)
    with pytest.raises(RuntimeError, match="BILI_NOT_FOUND"):
        module._binary()


def test_search_builds_cli_argv(module: Any, monkeypatch: pytest.MonkeyPatch) -> None:
    seen: list[list[str]] = []

    def fake_run(cmd: list[str], **_kwargs: Any) -> Any:
        seen.append(cmd)
        return _fake_run(stdout=json.dumps({"items": [], "total": 0}))

    monkeypatch.setattr(subprocess, "run", fake_run)
    result = asyncio.run(module.bili_search("rust", 2, 5, "click"))
    assert json.loads(result)["total"] == 0
    assert seen[0][1:] == [
        "search",
        "rust",
        "--page",
        "2",
        "--page-size",
        "5",
        "--order",
        "click",
    ]
    assert Path(seen[0][0]).name in {"bili", "bili.exe"}


def test_cli_error_message_is_surfaced(module: Any, monkeypatch: pytest.MonkeyPatch) -> None:
    payload = json.dumps({"error": {"code": "not_logged_in", "message": "请先登录"}})
    monkeypatch.setattr(subprocess, "run", lambda *_a, **_k: _fake_run(3, payload, ""))
    with pytest.raises(RuntimeError, match="请先登录"):
        asyncio.run(module.bili_auth_status())


def test_interact_requires_confirm(module: Any, monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(
        subprocess,
        "run",
        lambda *_a, **_k: pytest.fail("subprocess must not run without confirm"),
    )
    with pytest.raises(RuntimeError, match="confirm=true"):
        asyncio.run(module.bili_interact("like", "BV1xx411c7mD"))


def test_upload_stage_passes_cover_when_present(
    module: Any, monkeypatch: pytest.MonkeyPatch
) -> None:
    seen: list[list[str]] = []

    def fake_run(cmd: list[str], **_kwargs: Any) -> Any:
        seen.append(cmd)
        return _fake_run(stdout=json.dumps({"stage_id": "1"}))

    monkeypatch.setattr(subprocess, "run", fake_run)
    asyncio.run(
        module.bili_upload_stage(
            file_path="C:/v/a.mp4",
            title="标题",
            cover_path="C:/v/c.png",
            tags="a,b",
        )
    )
    argv = seen[0][1:]
    assert argv[:3] == ["upload", "stage", "--file"]
    assert "--cover" in argv and "C:/v/c.png" in argv
    assert "--confirm" not in argv
