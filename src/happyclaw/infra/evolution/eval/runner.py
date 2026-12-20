"""Run the golden suite against one agent and produce a snapshot."""

from __future__ import annotations

import asyncio
import time
from collections.abc import AsyncIterator, Callable
from contextlib import suppress
from dataclasses import dataclass, field
from typing import Any
from uuid import uuid4

from happyclaw.infra.evolution.eval.golden import GoldenTask
from happyclaw.infra.evolution.eval.metrics import EvalSnapshot, TaskResult

StreamFn = Callable[[str, dict[str, Any]], AsyncIterator[Any]]


@dataclass
class _Accumulator:
    text: list[str] = field(default_factory=list)
    tool_calls: list[str] = field(default_factory=list)
    tool_results: int = 0
    tool_errors: int = 0
    tokens: int = 0


def _consume(chunk: Any, acc: _Accumulator) -> None:
    """Fold one harness chunk into the accumulator, tolerating unknown shapes."""
    if not isinstance(chunk, dict):
        return
    kind = chunk.get("type")
    if kind == "token":
        content = chunk.get("content")
        if isinstance(content, str):
            acc.text.append(content)
    elif kind == "tool_call_chunk":
        name = chunk.get("name") or chunk.get("tool")
        if isinstance(name, str) and name:
            acc.tool_calls.append(name)
    elif kind == "tool_result":
        acc.tool_results += 1
        if chunk.get("ok") is False or chunk.get("error"):
            acc.tool_errors += 1
    usage = chunk.get("usage")
    if isinstance(usage, dict):
        with suppress(TypeError, ValueError):
            acc.tokens += int(usage.get("total_tokens") or 0)


class EvalRunner:
    """Execute the suite through the same stream entry the gateway uses."""

    def __init__(
        self,
        *,
        stream: StreamFn,
        clock: Callable[[], float] = time.time,
        timeout_s: int = 120,
    ) -> None:
        self._stream = stream
        self._clock = clock
        self._timeout_s = max(int(timeout_s), 1)

    async def run(
        self,
        *,
        agent_id: str,
        suite: list[GoldenTask],
        version: str,
        suite_id: str = "default",
    ) -> EvalSnapshot:
        results: list[TaskResult] = []
        for task in suite:
            results.append(await self._run_task(agent_id, task))
        return EvalSnapshot.build(
            suite_id=suite_id,
            agent_id=agent_id,
            version=version,
            results=results,
            created_at=int(self._clock()),
        )

    async def _run_task(self, agent_id: str, task: GoldenTask) -> TaskResult:
        started = time.monotonic()
        acc = _Accumulator()
        error: str | None = None
        request = {
            "messages": [{"role": "user", "content": task.prompt}],
            "thread_id": f"eval-{task.id}-{uuid4().hex[:8]}",
        }
        try:
            await asyncio.wait_for(self._drain(agent_id, request, acc), self._timeout_s)
        except TimeoutError:
            error = "timeout"
        except Exception as exc:  # noqa: BLE001 - one bad task must not abort the suite
            error = f"{type(exc).__name__}: {exc}"
        latency_ms = int((time.monotonic() - started) * 1000)
        text = "".join(acc.text)
        ok = error is None
        if ok:
            ok = all(needle in text for needle in task.contains)
            ok = ok and not any(needle in text for needle in task.not_contains)
            ok = ok and all(name in acc.tool_calls for name in task.tool_calls)
            ok = ok and (task.max_latency_ms <= 0 or latency_ms <= task.max_latency_ms)
        return TaskResult(
            task_id=task.id,
            ok=ok,
            latency_ms=latency_ms,
            tokens=acc.tokens,
            tool_calls=tuple(acc.tool_calls),
            tool_errors=acc.tool_errors,
            error=error,
        )

    async def _drain(
        self, agent_id: str, request: dict[str, Any], acc: _Accumulator
    ) -> None:
        async for chunk in self._stream(agent_id, request):
            _consume(chunk, acc)


__all__ = ["EvalRunner", "StreamFn"]
