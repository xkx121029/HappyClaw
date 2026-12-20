"""Evaluation: golden suite, snapshots, regression detection and the runner."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

from happyclaw.infra.evolution.eval.compare import compare
from happyclaw.infra.evolution.eval.golden import DEFAULT_TASKS, GoldenTask, load_suite
from happyclaw.infra.evolution.eval.metrics import EvalSnapshot, EvalStore, TaskResult
from happyclaw.infra.evolution.eval.runner import EvalRunner
from happyclaw.infra.utils.paths import PathLayout


def _snapshot(**overrides: object) -> EvalSnapshot:
    data: dict[str, object] = {
        "suite_id": "default",
        "agent_id": "main",
        "version": "v1",
        "results": [TaskResult(task_id="a", ok=True, latency_ms=100, tokens=10)],
        "created_at": 1,
    }
    data.update(overrides)
    return EvalSnapshot.build(**data)  # type: ignore[arg-type]


def test_load_suite_defaults_and_custom(tmp_path: Path, monkeypatch: Any) -> None:
    assert len(load_suite(None)) == len(DEFAULT_TASKS)

    broken = tmp_path / "broken.json"
    broken.write_text("{not json", encoding="utf-8")
    assert len(load_suite(broken)) == len(DEFAULT_TASKS)

    custom = tmp_path / "tasks.json"
    custom.write_text(
        json.dumps(
            [
                {
                    "id": "t1",
                    "prompt": "hi",
                    "expect": {"contains": ["ok"], "max_latency_ms": 1000},
                }
            ]
        ),
        encoding="utf-8",
    )
    suite = load_suite(custom)
    assert [task.id for task in suite] == ["t1"]
    assert suite[0].contains == ("ok",)

    monkeypatch.setenv("HAPPYCLAW_EVOLUTION_GOLDEN", str(custom))
    assert [task.id for task in load_suite(None)] == ["t1"]


def test_snapshot_metrics() -> None:
    snapshot = _snapshot(
        results=[
            TaskResult(task_id="a", ok=True, latency_ms=100, tokens=10, tool_calls=("x",)),
            TaskResult(task_id="b", ok=False, latency_ms=300, tokens=20, tool_errors=1),
        ]
    )
    assert snapshot.total == 2
    assert snapshot.passed == 1
    assert snapshot.pass_rate == 0.5
    assert snapshot.p50_latency_ms == 300
    assert snapshot.tokens == 30
    assert snapshot.tool_error_rate == 1.0


def test_store_roundtrip(tmp_path: Path) -> None:
    store = EvalStore(PathLayout(tmp_path / "home"))
    snapshot = _snapshot()
    store.save(snapshot)
    loaded = store.load(snapshot.id)
    assert loaded is not None
    assert loaded.id == snapshot.id
    assert store.latest("main") is not None
    assert [item.id for item in store.list(agent_id="main")] == [snapshot.id]


def test_compare_detects_regressions() -> None:
    before = _snapshot(
        results=[
            TaskResult(task_id="a", ok=True, latency_ms=100, tokens=10),
            TaskResult(task_id="b", ok=True, latency_ms=100, tokens=10),
        ]
    )
    after = _snapshot(
        results=[
            TaskResult(task_id="a", ok=False, latency_ms=300, tokens=40, tool_errors=1),
            TaskResult(task_id="b", ok=True, latency_ms=300, tokens=40),
        ]
    )
    metrics = {item.metric for item in compare(before, after)}
    assert {"pass_rate", "p50_latency_ms", "tokens", "tool_error_rate"} <= metrics


def test_compare_ignores_empty_snapshots() -> None:
    empty = _snapshot(results=[])
    assert compare(empty, _snapshot()) == []
    assert compare(_snapshot(), empty) == []


async def _stream(agent_id: str, request: dict[str, object]):
    yield {"type": "token", "content": "好的，"}
    yield {"type": "token", "content": "已创建"}
    yield {"type": "tool_call_chunk", "name": "cronjob_create"}
    yield {"type": "tool_result", "ok": True}
    yield {"type": "usage", "usage": {"total_tokens": 12}}


async def test_runner_collects_chunks() -> None:
    runner = EvalRunner(stream=_stream, timeout_s=5)
    task = GoldenTask(
        id="t1",
        prompt="x",
        contains=("已创建",),
        tool_calls=("cronjob_create",),
        max_latency_ms=5000,
    )
    snapshot = await runner.run(agent_id="main", suite=[task], version="v1")
    assert snapshot.passed == 1
    assert snapshot.tokens == 12
    assert snapshot.results[0].tool_calls == ("cronjob_create",)


async def test_runner_marks_failed_expectation() -> None:
    runner = EvalRunner(stream=_stream, timeout_s=5)
    task = GoldenTask(id="t1", prompt="x", not_contains=("已创建",))
    snapshot = await runner.run(agent_id="main", suite=[task], version="v1")
    assert snapshot.failed == 1
    assert snapshot.results[0].ok is False
