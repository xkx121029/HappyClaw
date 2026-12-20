"""Toolchain pipeline: node resolution, builds, native modules and caching."""

from __future__ import annotations

import json
import os
import sys
from pathlib import Path

import pytest

from happyclaw.infra.agents.plugins import plugin_build
from happyclaw.infra.agents.plugins.node_deps import _node_declared_gaps
from happyclaw.infra.agents.plugins.plugin_build import (
    BUILD_LOCK_NAME,
    BUILD_RECORD_NAME,
    ENGINE_UNSATISFIED,
    NATIVE_TOOLCHAIN_MISSING,
    NODE_MISSING,
    PACKAGE_MISSING,
    declared_dependency_gaps,
    ensure_plugin_ready,
    resolve_node,
)


def _write_package(slot: Path, payload: dict) -> None:
    slot.mkdir(parents=True, exist_ok=True)
    (slot / "package.json").write_text(json.dumps(payload), encoding="utf-8")


@pytest.fixture
def node(monkeypatch: pytest.MonkeyPatch):
    info = {"path": sys.executable, "version": "20.11.0", "source": "test"}
    monkeypatch.setattr(plugin_build, "resolve_node", lambda: dict(info))
    return info


def test_missing_package_json(tmp_path: Path) -> None:
    result = ensure_plugin_ready(tmp_path)
    assert result.ok is False
    assert result.code == PACKAGE_MISSING


def test_missing_node(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    _write_package(tmp_path, {"name": "x", "version": "1.0.0"})
    monkeypatch.setattr(
        plugin_build, "resolve_node", lambda: {"path": None, "version": None, "source": None}
    )
    result = ensure_plugin_ready(tmp_path)
    assert (result.ok, result.code, result.stage) == (False, NODE_MISSING, "node")


def test_engine_unsatisfied(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    _write_package(
        tmp_path,
        {"name": "x", "version": "1.0.0", "engines": {"node": ">=22"}},
    )
    monkeypatch.setattr(
        plugin_build,
        "resolve_node",
        lambda: {"path": sys.executable, "version": "18.19.0", "source": "test"},
    )
    result = ensure_plugin_ready(tmp_path)
    assert (result.ok, result.code) == (False, ENGINE_UNSATISFIED)


def test_simple_bundle_probes_and_caches(tmp_path: Path, node, monkeypatch: pytest.MonkeyPatch) -> None:
    _write_package(tmp_path, {"name": "x", "version": "1.0.0", "main": "index.js"})
    (tmp_path / "index.js").write_text("export const name = 'x';", encoding="utf-8")
    monkeypatch.setattr(
        plugin_build,
        "_probe_dsh_entry",
        lambda slot, entry, **_: {
            "attempted": True,
            "ok": True,
            "code": None,
            "message": "ok",
        },
    )

    first = ensure_plugin_ready(tmp_path)
    assert first.ok is True
    assert (tmp_path / BUILD_RECORD_NAME).is_file()

    calls: list[str] = []
    monkeypatch.setattr(
        plugin_build,
        "_probe_dsh_entry",
        lambda slot, entry, **_: calls.append("probe") or {"ok": True},
    )
    second = ensure_plugin_ready(tmp_path)
    assert second.ok is True and second.cached is True
    assert calls == []


def test_typescript_entry_without_toolchain(tmp_path: Path, node, monkeypatch: pytest.MonkeyPatch) -> None:
    _write_package(tmp_path, {"name": "x", "version": "1.0.0", "main": "src/index.ts"})
    (tmp_path / "src").mkdir()
    (tmp_path / "src" / "index.ts").write_text("export const x = 1;", encoding="utf-8")
    monkeypatch.setattr(plugin_build, "_manager", lambda: None)
    monkeypatch.setattr(
        plugin_build,
        "_install_dsh_dependencies",
        lambda *args, **kwargs: {
            "status": "skipped",
            "manager": None,
            "missing": [],
            "code": None,
            "message": "no deps",
        },
    )
    result = ensure_plugin_ready(tmp_path)
    assert result.ok is False
    assert result.code == plugin_build.BUILD_TOOL_MISSING


def test_native_bundle_without_toolchain(tmp_path: Path, node, monkeypatch: pytest.MonkeyPatch) -> None:
    _write_package(
        tmp_path,
        {"name": "x", "version": "1.0.0", "main": "index.js", "dependencies": {"better-sqlite3": "1"}},
    )
    (tmp_path / "index.js").write_text("export {};", encoding="utf-8")
    (tmp_path / "node_modules" / "better-sqlite3").mkdir(parents=True)
    monkeypatch.setattr(plugin_build, "_manager", lambda: None)
    result = ensure_plugin_ready(tmp_path)
    assert result.ok is False
    assert result.code == NATIVE_TOOLCHAIN_MISSING


def test_lock_contention_returns_stable_code(
    tmp_path: Path, node, monkeypatch: pytest.MonkeyPatch
) -> None:
    _write_package(tmp_path, {"name": "x", "version": "1.0.0", "main": "index.js"})
    (tmp_path / "index.js").write_text("export {};", encoding="utf-8")
    (tmp_path / BUILD_LOCK_NAME).write_text(str(os.getpid()), encoding="utf-8")
    monkeypatch.setattr(plugin_build, "BUILD_LOCK_WAIT_SECONDS", 0.0)
    result = ensure_plugin_ready(tmp_path)
    assert result.ok is False
    assert result.code == plugin_build.BUILD_LOCKED


def test_declared_dependency_gaps_include_dev(tmp_path: Path) -> None:
    slot = tmp_path
    _write_package(
        slot,
        {
            "name": "x",
            "version": "1.0.0",
            "dependencies": {"left-pad": "1"},
            "devDependencies": {"typescript": "5"},
        },
    )
    (slot / "node_modules" / "left-pad").mkdir(parents=True)
    assert _node_declared_gaps(slot, json.loads((slot / "package.json").read_text()), include_dev=False) == []
    assert declared_dependency_gaps(slot, include_dev=True) == ["typescript"]
    assert declared_dependency_gaps(slot, include_dev=False) == []


def test_resolve_node_prefers_explicit_env(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    import shutil

    node_path = shutil.which("node") or shutil.which("node.exe")
    if not node_path:
        pytest.skip("Node is not installed on this machine")
    monkeypatch.setenv("HAPPYCLAW_NODE_BINARY", node_path)
    monkeypatch.setenv("HAPPYCLAW_HOME", str(tmp_path / "home"))
    info = resolve_node()
    assert info["path"] == node_path
    assert info["source"] == "env"
    assert info["version"]
