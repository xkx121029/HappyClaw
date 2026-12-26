"""Tests for the backend OpenHands engine (no SDK install required)."""

from __future__ import annotations

import json
import subprocess
from pathlib import Path

import pytest

from happyclaw.infra.openhands import OpenHandsEngine, OpenHandsError


def _proc(returncode: int = 0, stdout: str = "", stderr: str = "") -> subprocess.CompletedProcess[str]:
    return subprocess.CompletedProcess([], returncode, stdout, stderr)


def _fake_python(tmp_path: Path) -> Path:
    py = tmp_path / "python.exe"
    py.touch()
    return py


def test_status_unavailable_when_python_missing(tmp_path: Path) -> None:
    engine = OpenHandsEngine(python=tmp_path / "does-not-exist")
    status = engine.status()
    assert status.available is False
    assert "bootstrap.py" in status.hint


def test_status_available_when_probe_ok(tmp_path: Path) -> None:
    calls: list[list[str]] = []

    def executor(args: list[str], *, input: str | None, timeout: int) -> subprocess.CompletedProcess[str]:
        calls.append(args)
        return _proc(0)

    engine = OpenHandsEngine(python=_fake_python(tmp_path), executor=executor)
    status = engine.status()
    assert status.available is True
    assert status.runtime is not None
    assert any("import openhands.sdk" in " ".join(c) for c in calls)


def test_status_unavailable_when_probe_fails(tmp_path: Path) -> None:
    engine = OpenHandsEngine(
        python=_fake_python(tmp_path),
        executor=lambda args, *, input, timeout: _proc(1, stderr="ModuleNotFoundError"),
    )
    status = engine.status()
    assert status.available is False
    assert "WSL" in status.hint


def test_run_success_injects_gate(tmp_path: Path) -> None:
    seen: dict[str, object] = {}

    def executor(args: list[str], *, input: str | None, timeout: int) -> subprocess.CompletedProcess[str]:
        if input is not None:
            seen["job"] = json.loads(input)
            return _proc(0, json.dumps({"ok": True, "detail": "done"}))
        return _proc(0)  # status probe

    engine = OpenHandsEngine(python=_fake_python(tmp_path), executor=executor)
    result = engine.run("fix lint", workspace=tmp_path)
    assert result.ok is True
    assert "agent_gate.py" in seen["job"]["task"]  # type: ignore[index]
    assert seen["job"]["workspace"] == str(tmp_path.resolve())


def test_run_without_gate(tmp_path: Path) -> None:
    seen: dict[str, object] = {}

    def executor(args: list[str], *, input: str | None, timeout: int) -> subprocess.CompletedProcess[str]:
        if input is not None:
            seen["job"] = json.loads(input)
            return _proc(0, json.dumps({"ok": True}))
        return _proc(0)

    engine = OpenHandsEngine(python=_fake_python(tmp_path), executor=executor)
    engine.run("say hi", workspace=tmp_path, accept_gate=False)
    assert "agent_gate.py" not in seen["job"]["task"]  # type: ignore[index]


def test_run_rejects_empty_task(tmp_path: Path) -> None:
    engine = OpenHandsEngine(python=_fake_python(tmp_path))
    with pytest.raises(OpenHandsError):
        engine.run("   ", workspace=tmp_path)


def test_run_rejects_missing_workspace(tmp_path: Path) -> None:
    engine = OpenHandsEngine(python=_fake_python(tmp_path))
    with pytest.raises(OpenHandsError):
        engine.run("task", workspace=tmp_path / "nope")


def test_run_raises_when_unavailable(tmp_path: Path) -> None:
    engine = OpenHandsEngine(
        python=_fake_python(tmp_path),
        executor=lambda args, *, input, timeout: _proc(1, stderr="broken"),
    )
    with pytest.raises(OpenHandsError):
        engine.run("task", workspace=tmp_path)


def test_run_bad_runner_output(tmp_path: Path) -> None:
    def executor(args: list[str], *, input: str | None, timeout: int) -> subprocess.CompletedProcess[str]:
        if input is not None:
            return _proc(0, "not json")
        return _proc(0)

    engine = OpenHandsEngine(python=_fake_python(tmp_path), executor=executor)
    with pytest.raises(OpenHandsError, match="Invalid runner output"):
        engine.run("task", workspace=tmp_path)
