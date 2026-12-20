"""The agent tool files a proposal and never edits the file itself."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from happyclaw.infra.evolution.tool import EVOLUTION_TOOL, build_evolution_tool
from happyclaw.infra.utils.paths import PathLayout


def _call(tool: object, **overrides: object) -> dict[str, object]:
    payload: dict[str, object] = {
        "kind": "soul",
        "target_path": "SOUL.md",
        "title": "把重试写进准则",
        "rationale": "上轮任务超时后直接放弃",
        "content": "# 工作准则\n\n## 失败先重试一次\n",
        "evidence": "两次超时",
    }
    payload.update(overrides)
    return json.loads(tool.invoke(payload))  # type: ignore[attr-defined]


def test_tool_records_a_proposal_without_writing(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.delenv("HAPPYCLAW_EVOLUTION", raising=False)
    workspace = tmp_path / "home" / "agents" / "main"
    workspace.mkdir(parents=True)

    tool = build_evolution_tool(paths=PathLayout(tmp_path / "home"), agent_id="main")
    result = _call(tool)

    assert tool.name == EVOLUTION_TOOL
    assert result["status"] == "ok"
    assert isinstance(result["proposal_id"], str) and result["proposal_id"]
    assert result["gate"]["status"] == "pass"  # type: ignore[index]
    # The tool must not touch the workspace file: applying is the user's call.
    assert not (workspace / "SOUL.md").exists()


def test_tool_reports_a_typed_error_for_a_bad_target(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.delenv("HAPPYCLAW_EVOLUTION", raising=False)
    (tmp_path / "home" / "agents" / "main").mkdir(parents=True)

    tool = build_evolution_tool(paths=PathLayout(tmp_path / "home"), agent_id="main")
    result = _call(tool, target_path="../escape.md")

    assert result["status"] == "error"
    assert result["code"] == "EVOLUTION_TARGET_INVALID"
