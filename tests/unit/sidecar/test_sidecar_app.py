"""Sidecar turn state machine: chunk mapping, approval round-trip, cancel."""

from __future__ import annotations

import asyncio
import json
from collections.abc import AsyncIterator
from typing import Any

import pytest

from happyclaw.infra.sidecar.app import SidecarApp


class StubRuntime:
    """Minimal stand-in for :class:`SidecarRuntime` (no DB, no harness)."""

    locale = "zh"

    def __init__(
        self,
        chunks: list[dict[str, Any]],
        resumed: list[dict[str, Any]] | None = None,
    ) -> None:
        self._chunks = list(chunks)
        self._resumed = list(resumed or [])
        self.decisions: list[dict[str, Any]] | None = None
        self.cancelled: tuple[str, str] | None = None
        self.requests: list[tuple[str, str, str, str | None]] = []
        self.closed = False

    async def wait_ready(self) -> None:
        return None

    async def close(self) -> None:
        self.closed = True

    def turn_request(
        self, agent_id: str, thread_id: str, text: str, model: str | None
    ) -> dict[str, Any]:
        self.requests.append((agent_id, thread_id, text, model))
        return {"thread_id": thread_id, "text": text}

    async def stream(self, agent_id: str, request: dict[str, Any]) -> AsyncIterator[dict[str, Any]]:
        for chunk in self._chunks:
            yield chunk

    async def resume(
        self, agent_id: str, thread_id: str, decisions: list[dict[str, Any]]
    ) -> AsyncIterator[dict[str, Any]]:
        self.decisions = decisions
        for chunk in self._resumed:
            yield chunk

    def cancel(self, agent_id: str, thread_id: str) -> None:
        self.cancelled = (agent_id, thread_id)


def _collector() -> tuple[list[dict[str, Any]], Any]:
    frames: list[dict[str, Any]] = []

    async def emit(payload: dict[str, Any]) -> None:
        frames.append(payload)

    return frames, emit


def _request(turn_id: str = "t1", **extra: Any) -> str:
    payload = {"type": "request", "id": turn_id, "agent_id": "a1", "text": "hi", **extra}
    return json.dumps(payload)


def _kinds(frames: list[dict[str, Any]]) -> list[str]:
    return [str(f.get("kind")) for f in frames if f.get("type") == "chunk"]


async def _wait_for(frames: list[dict[str, Any]], pred: Any, *, attempts: int = 200) -> None:
    for _ in range(attempts):
        if any(pred(f) for f in frames):
            return
        await asyncio.sleep(0.01)
    raise AssertionError(f"timed out waiting; frames={frames}")


@pytest.mark.asyncio
async def test_turn_maps_harness_chunks_to_protocol_frames() -> None:
    frames, emit = _collector()
    runtime = StubRuntime(
        [
            {"type": "token", "content": "hi"},
            {"type": "reasoning", "content": "想"},
            {"type": "tool_call_chunk", "index": 0, "name": "read_"},
            {"type": "tool_call_chunk", "index": 0, "name": "file", "args": "{}"},
        ]
    )
    app = SidecarApp(runtime, emit)  # type: ignore[arg-type]

    await app.handle_line(_request(thread_id="th1"))
    await app.drain_turns()

    assert frames[0] == {"type": "response", "id": "t1", "ok": True, "phase": "started"}
    assert _kinds(frames) == ["text", "thinking", "tool_call"]
    assert [f.get("delta") for f in frames if f.get("type") == "chunk"] == ["hi", "想", "read_file"]
    assert [f["seq"] for f in frames if f.get("type") == "chunk"] == [0, 1, 2]
    assert frames[-1] == {"type": "response", "id": "t1", "ok": True, "phase": "finished"}
    assert runtime.requests == [("a1", "th1", "hi", None)]


@pytest.mark.asyncio
async def test_approval_pauses_the_turn_and_resume_continues_it() -> None:
    frames, emit = _collector()
    runtime = StubRuntime(
        [
            {"type": "token", "content": "before"},
            {
                "type": "hitl_required",
                "request": {"action_requests": [{"name": "run_shell", "args": {"cmd": "ls"}}]},
            },
        ],
        resumed=[{"type": "token", "content": "after"}],
    )
    app = SidecarApp(runtime, emit)  # type: ignore[arg-type]

    await app.handle_line(_request(thread_id="th1"))
    await _wait_for(frames, lambda f: f.get("kind") == "approval_request")

    approval = next(f for f in frames if f.get("kind") == "approval_request")["approval"]
    assert approval["options"]
    assert approval["question"]

    await app.handle_line(
        json.dumps(
            {
                "type": "request",
                "id": approval["approval_id"],
                "agent_id": "a1",
                "text": approval["options"][0],
            }
        )
    )
    await app.drain_turns()

    assert runtime.decisions == [{"type": "approve"}]
    assert [f.get("delta") for f in frames if f.get("kind") == "text"] == ["before", "after"]
    assert {
        "type": "response",
        "id": approval["approval_id"],
        "ok": True,
        "phase": "finished",
    } in frames


@pytest.mark.asyncio
async def test_reject_choice_maps_to_reject_decisions() -> None:
    frames, emit = _collector()
    runtime = StubRuntime(
        [
            {
                "type": "hitl_required",
                "request": {
                    "action_requests": [
                        {"name": "a", "args": {}},
                        {"name": "b", "args": {}},
                    ]
                },
            }
        ],
        resumed=[],
    )
    app = SidecarApp(runtime, emit)  # type: ignore[arg-type]

    await app.handle_line(_request(thread_id="th1"))
    await _wait_for(frames, lambda f: f.get("kind") == "approval_request")
    approval = next(f for f in frames if f.get("kind") == "approval_request")["approval"]

    await app.handle_line(
        json.dumps(
            {
                "type": "request",
                "id": approval["approval_id"],
                "agent_id": "a1",
                "text": approval["default_option"],
            }
        )
    )
    await app.drain_turns()

    assert runtime.decisions is not None
    assert [d["type"] for d in runtime.decisions] == ["reject", "reject"]


@pytest.mark.asyncio
async def test_cancel_stops_the_turn_and_reports_cancelled() -> None:
    frames, emit = _collector()

    class BlockingRuntime(StubRuntime):
        def __init__(self) -> None:
            super().__init__([])
            self.gate = asyncio.Event()

        async def stream(
            self, agent_id: str, request: dict[str, Any]
        ) -> AsyncIterator[dict[str, Any]]:
            await self.gate.wait()
            if False:  # pragma: no cover - keeps this an async generator
                yield {}

    runtime = BlockingRuntime()
    app = SidecarApp(runtime, emit)  # type: ignore[arg-type]

    await app.handle_line(_request(thread_id="th1"))
    await asyncio.sleep(0.02)
    await app.handle_line(json.dumps({"type": "cancel", "id": "t1", "reason": "user"}))
    await app.drain_turns()

    assert runtime.cancelled == ("a1", "th1")
    assert frames[-1] == {
        "type": "response",
        "id": "t1",
        "ok": False,
        "phase": "finished",
        "error": {"code": "CANCELLED", "message": "turn cancelled"},
    }


@pytest.mark.asyncio
async def test_failed_turn_reports_its_code() -> None:
    frames, emit = _collector()
    runtime = StubRuntime([{"type": "error", "message": "bad key", "error_code": "PROVIDER_AUTH"}])
    app = SidecarApp(runtime, emit)  # type: ignore[arg-type]

    await app.handle_line(_request(thread_id="th1"))
    await app.drain_turns()

    assert frames[-1]["ok"] is False
    assert frames[-1]["error"] == {"code": "PROVIDER_AUTH", "message": "bad key"}


def test_health_flag_exits_without_booting(capsys: pytest.CaptureFixture[str]) -> None:
    from happyclaw.infra.sidecar import main

    assert main(["--health"]) == 0
    assert json.loads(capsys.readouterr().out.strip()) == {"ok": True}
