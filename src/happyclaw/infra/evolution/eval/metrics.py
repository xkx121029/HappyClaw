"""Evaluation snapshots: one immutable record per suite run."""

from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path
from typing import Any

from happyclaw.infra.evolution.storage import JsonStore
from happyclaw.infra.evolution.targets import evolution_root
from happyclaw.infra.utils.paths import PathLayout
from happyclaw.infra.utils.ulid import new_ulid


def _int(value: Any, default: int = 0) -> int:
    try:
        return int(value)
    except (TypeError, ValueError):
        return default


def _float(value: Any, default: float = 0.0) -> float:
    try:
        return float(value)
    except (TypeError, ValueError):
        return default


@dataclass(frozen=True)
class TaskResult:
    task_id: str
    ok: bool
    latency_ms: int
    tokens: int
    tool_calls: tuple[str, ...] = ()
    tool_errors: int = 0
    error: str | None = None

    def to_dict(self) -> dict[str, Any]:
        return {
            "task_id": self.task_id,
            "ok": self.ok,
            "latency_ms": self.latency_ms,
            "tokens": self.tokens,
            "tool_calls": list(self.tool_calls),
            "tool_errors": self.tool_errors,
            "error": self.error,
        }

    @classmethod
    def from_dict(cls, payload: Any) -> TaskResult:
        data = payload if isinstance(payload, dict) else {}
        calls = data.get("tool_calls")
        return cls(
            task_id=str(data.get("task_id") or ""),
            ok=bool(data.get("ok")),
            latency_ms=_int(data.get("latency_ms")),
            tokens=_int(data.get("tokens")),
            tool_calls=tuple(str(item) for item in calls) if isinstance(calls, list) else (),
            tool_errors=_int(data.get("tool_errors")),
            error=str(data["error"]) if data.get("error") else None,
        )


@dataclass(frozen=True)
class EvalSnapshot:
    id: str
    suite_id: str
    agent_id: str
    version: str
    total: int
    passed: int
    failed: int
    p50_latency_ms: int
    tokens: int
    tool_error_rate: float
    created_at: int
    results: tuple[TaskResult, ...] = ()

    @property
    def pass_rate(self) -> float:
        return self.passed / self.total if self.total else 0.0

    def to_dict(self) -> dict[str, Any]:
        return {
            "id": self.id,
            "suite_id": self.suite_id,
            "agent_id": self.agent_id,
            "version": self.version,
            "total": self.total,
            "passed": self.passed,
            "failed": self.failed,
            "pass_rate": round(self.pass_rate, 4),
            "p50_latency_ms": self.p50_latency_ms,
            "tokens": self.tokens,
            "tool_error_rate": round(self.tool_error_rate, 4),
            "created_at": self.created_at,
            "results": [item.to_dict() for item in self.results],
        }

    @classmethod
    def from_dict(cls, payload: Any) -> EvalSnapshot:
        data = payload if isinstance(payload, dict) else {}
        results = data.get("results")
        return cls(
            id=str(data.get("id") or ""),
            suite_id=str(data.get("suite_id") or "default"),
            agent_id=str(data.get("agent_id") or ""),
            version=str(data.get("version") or ""),
            total=_int(data.get("total")),
            passed=_int(data.get("passed")),
            failed=_int(data.get("failed")),
            p50_latency_ms=_int(data.get("p50_latency_ms")),
            tokens=_int(data.get("tokens")),
            tool_error_rate=_float(data.get("tool_error_rate")),
            created_at=_int(data.get("created_at")),
            results=tuple(
                TaskResult.from_dict(item) for item in results if isinstance(item, dict)
            )
            if isinstance(results, list)
            else (),
        )

    @classmethod
    def build(
        cls,
        *,
        suite_id: str,
        agent_id: str,
        version: str,
        results: list[TaskResult],
        created_at: int,
    ) -> EvalSnapshot:
        latencies = sorted(item.latency_ms for item in results)
        p50 = latencies[len(latencies) // 2] if latencies else 0
        tool_errors = sum(item.tool_errors for item in results)
        tool_calls = sum(len(item.tool_calls) for item in results)
        passed = sum(1 for item in results if item.ok)
        denominator = max(tool_calls, tool_errors)
        return cls(
            id=new_ulid(),
            suite_id=suite_id,
            agent_id=agent_id,
            version=version,
            total=len(results),
            passed=passed,
            failed=len(results) - passed,
            p50_latency_ms=p50,
            tokens=sum(item.tokens for item in results),
            tool_error_rate=(tool_errors / denominator) if denominator else 0.0,
            created_at=created_at,
            results=tuple(results),
        )


class EvalStore:
    """Persist snapshots under ``evolution/eval/<id>.json``."""

    def __init__(self, paths: PathLayout) -> None:
        self._store = JsonStore(evolution_root(paths))

    def save(self, snapshot: EvalSnapshot) -> Path:
        return self._store.write(f"eval/{snapshot.id}.json", snapshot.to_dict())

    def load(self, snapshot_id: str) -> EvalSnapshot | None:
        payload = self._store.read(f"eval/{snapshot_id}.json")
        return EvalSnapshot.from_dict(payload) if isinstance(payload, dict) else None

    def latest(self, agent_id: str) -> EvalSnapshot | None:
        for payload in self._store.list_documents("eval"):
            snapshot = EvalSnapshot.from_dict(payload)
            if snapshot.agent_id == agent_id:
                return snapshot
        return None

    def list(self, *, agent_id: str | None = None, limit: int = 20) -> list[EvalSnapshot]:
        snapshots = [EvalSnapshot.from_dict(item) for item in self._store.list_documents("eval")]
        if agent_id:
            snapshots = [item for item in snapshots if item.agent_id == agent_id]
        return snapshots[: max(int(limit), 1)]


__all__ = ["EvalSnapshot", "EvalStore", "TaskResult"]
