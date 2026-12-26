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
    "bili_feed",
    "bili_watch",
    "bili_dynamic_post",
    "bili_dynamic_list",
    "bili_dm_sessions",
    "bili_dm_messages",
    "bili_dm_send",
    "bili_dm_reply",
    "bili_loop_status",
    "bili_loop_config",
    "bili_loop_step",
    "bili_loop_run",
    "bili_loop_reset",
    "bili_loop_model_test",
    "bili_loop_start",
    "bili_loop_stop",
    "bili_loop_models",
    "bili_loop_use_model",
}


@pytest.fixture(autouse=True)
def _isolate_data_dir(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setenv("HAPPYCLAW_BILI_DATA_DIR", str(tmp_path / "plugin-data"))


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


def _provider(
    name: str = "deepseek",
    kind: str = "openai",
    base_url: str = "https://api.deepseek.com/v1",
    api_key: str = "sk-x",
    enabled: int = 1,
    models: list[dict[str, Any]] | None = None,
) -> Any:
    row = SimpleNamespace(
        name=name,
        kind=kind,
        base_url=base_url,
        api_key=api_key,
        enabled=enabled,
    )
    row.get_models = lambda: (
        models
        if models is not None
        else [
            {"id": "deepseek-chat", "enabled": True},
            {"id": "deepseek-disabled", "enabled": False},
        ]
    )
    return row


def test_manifest_declares_sidebar_pages_and_invoke_tools() -> None:
    ui = parse_plugin_ui_meta(PLUGIN_DIR)
    assert ui is not None
    assert ui["nav"]["id"] == "bilibili"
    assert [page["id"] for page in ui["pages"]] == [
        "workbench",
        "social",
        "interactions",
        "autoloop",
        "reports",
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


def test_loop_status_merges_runner_state(module: Any, monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(
        subprocess,
        "run",
        lambda *_a, **_k: _fake_run(
            stdout=json.dumps({"cookie_present": True, "config": {"enabled": False}})
        ),
    )
    data = json.loads(asyncio.run(module.bili_loop_status()))
    assert data["runner"]["running"] is False
    assert data["config"]["enabled"] is False


def test_loop_start_requires_login(module: Any, monkeypatch: pytest.MonkeyPatch) -> None:
    seen: list[list[str]] = []

    def fake_run(cmd: list[str], **_kwargs: Any) -> Any:
        seen.append(cmd)
        return _fake_run(stdout=json.dumps({"cookie_present": False, "config": {}}))

    monkeypatch.setattr(subprocess, "run", fake_run)
    with pytest.raises(RuntimeError, match="登录"):
        asyncio.run(module.bili_loop_start())
    assert [cmd[1:3] for cmd in seen] == [["loop", "status"]]


def test_loop_start_enables_config_and_starts_runner(
    module: Any, monkeypatch: pytest.MonkeyPatch
) -> None:
    seen: list[list[str]] = []
    statuses = [
        {"cookie_present": True, "stopped_reason": "RISK: 风控", "config": {"enabled": False}},
        {"cookie_present": True, "stopped_reason": "", "config": {"enabled": True}},
    ]

    def fake_run(cmd: list[str], **_kwargs: Any) -> Any:
        seen.append(cmd)
        if cmd[1:3] == ["loop", "status"]:
            payload = statuses.pop(0) if statuses else {"cookie_present": True, "config": {"enabled": True}}
            return _fake_run(stdout=json.dumps(payload))
        return _fake_run(stdout=json.dumps({"config": {"enabled": True}}))

    monkeypatch.setattr(subprocess, "run", fake_run)
    started: list[bool] = []
    monkeypatch.setattr(module, "_runner_start", lambda: started.append(True) or True)
    data = json.loads(asyncio.run(module.bili_loop_start()))
    assert started == [True]
    assert ["loop", "reset", "--what", "stop"] in [cmd[1:] for cmd in seen]
    config_calls = [cmd for cmd in seen if cmd[1:3] == ["loop", "config"]]
    assert len(config_calls) == 1
    payload = json.loads(config_calls[0][config_calls[0].index("--payload") + 1])
    assert payload == {"enabled": True}
    assert data["config"]["enabled"] is True
    assert data["runner"]["running"] is False


def test_loop_stop_disables_config_and_stops_runner(
    module: Any, monkeypatch: pytest.MonkeyPatch
) -> None:
    seen: list[list[str]] = []

    def fake_run(cmd: list[str], **_kwargs: Any) -> Any:
        seen.append(cmd)
        return _fake_run(stdout=json.dumps({"cookie_present": True, "config": {"enabled": False}}))

    monkeypatch.setattr(subprocess, "run", fake_run)
    stopped: list[bool] = []
    monkeypatch.setattr(module, "_runner_stop", lambda: stopped.append(True) or True)
    data = json.loads(asyncio.run(module.bili_loop_stop()))
    assert stopped == [True]
    payload = json.loads(seen[0][seen[0].index("--payload") + 1])
    assert payload == {"enabled": False}
    assert data["runner"]["running"] is False


def test_runner_loop_persists_disable_on_risk_stop(
    module: Any, monkeypatch: pytest.MonkeyPatch
) -> None:
    calls: list[list[str]] = []
    outcomes = [
        {"executed": True, "action": "watch", "title": "标题"},
        {"executed": False, "stopped": True, "stopped_reason": "RISK: 风控"},
    ]

    def fake_run(args: list[str], **_kwargs: Any) -> Any:
        calls.append(args)
        if args[:2] == ["loop", "step"]:
            return outcomes.pop(0)
        return {}

    monkeypatch.setattr(module, "_run", fake_run)
    monkeypatch.setattr(
        module, "_read_loop_config", lambda: {"enabled": True, "min_interval_seconds": 0}
    )
    waits: list[float] = []

    class FakeStop:
        def is_set(self) -> bool:
            return False

        def wait(self, seconds: float) -> None:
            waits.append(seconds)

    module._RUNNER_STATE.update({"last_tick": 0, "last_result": None, "last_error": ""})
    module._runner_loop(FakeStop())
    assert waits and waits[0] >= 2
    assert calls[0] == ["loop", "step", "--confirm"]
    assert calls[-1][:2] == ["loop", "config"]
    assert json.loads(calls[-1][calls[-1].index("--payload") + 1]) == {"enabled": False}
    assert module._RUNNER_STATE["last_error"] == "RISK: 风控"


def test_loop_models_lists_hca_chat_models(
    module: Any, monkeypatch: pytest.MonkeyPatch
) -> None:
    rows = [
        _provider(),
        _provider(
            name="claude",
            kind="anthropic",
            base_url="https://api.anthropic.com",
            models=[{"id": "claude-x", "enabled": True}],
        ),
        _provider(name="nokey", api_key=""),
        _provider(name="off", enabled=0),
    ]
    monkeypatch.setattr(module, "_hca_provider_rows", lambda: rows)
    data = json.loads(asyncio.run(module.bili_loop_models()))
    assert [(item["provider_name"], item["model"]) for item in data["items"]] == [
        ("deepseek", "deepseek-chat"),
        ("claude", "claude-x"),
    ]
    by_name = {item["provider_name"]: item for item in data["items"]}
    assert by_name["deepseek"]["supported"] is True
    assert by_name["deepseek"]["protocol"] == "openai"
    assert by_name["claude"]["supported"] is False
    assert by_name["claude"]["protocol"] == "anthropic"


def test_loop_use_model_writes_hca_credentials(
    module: Any, monkeypatch: pytest.MonkeyPatch
) -> None:
    seen: list[list[str]] = []

    def fake_run(cmd: list[str], **_kwargs: Any) -> Any:
        seen.append(cmd)
        return _fake_run(
            stdout=json.dumps(
                {
                    "config": {
                        "model": {
                            "enabled": True,
                            "base_url": "https://api.deepseek.com/v1",
                            "model": "deepseek-chat",
                            "api_key_set": True,
                        }
                    }
                }
            )
        )

    monkeypatch.setattr(subprocess, "run", fake_run)
    monkeypatch.setattr(module, "_hca_provider_rows", lambda: [_provider()])
    data = json.loads(asyncio.run(module.bili_loop_use_model("deepseek", "deepseek-chat")))
    argv = seen[0][1:]
    assert argv[:3] == ["loop", "config", "--payload"]
    assert json.loads(argv[3]) == {
        "model": {
            "enabled": True,
            "base_url": "https://api.deepseek.com/v1",
            "model": "deepseek-chat",
            "api_key": "sk-x",
        }
    }
    assert data["used"]["provider_name"] == "deepseek"
    assert data["used"]["model"] == "deepseek-chat"


def test_loop_use_model_rejects_non_openai_provider(
    module: Any, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(
        subprocess,
        "run",
        lambda *_a, **_k: pytest.fail("must not write config for unsupported provider"),
    )
    monkeypatch.setattr(
        module,
        "_hca_provider_rows",
        lambda: [
            _provider(
                name="claude",
                kind="anthropic",
                base_url="https://api.anthropic.com",
                models=[{"id": "claude-x", "enabled": True}],
            )
        ],
    )
    with pytest.raises(RuntimeError, match="OpenAI"):
        asyncio.run(module.bili_loop_use_model("claude", "claude-x"))
