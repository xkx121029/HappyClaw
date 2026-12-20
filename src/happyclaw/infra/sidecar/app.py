"""Sidecar event loop: NDJSON in, ordered protocol frames out.

The host owns HTTP/WS/history; this process owns *turn execution*. One turn is
one ``request`` frame, answered by ``response{started}`` → ``chunk``* →
``response{finished}``. A pause for approval is a ``chunk{kind:approval_request}``
whose ``approval_id`` becomes the ``id`` of the reply ``request``.
"""

from __future__ import annotations

import asyncio
import contextlib
import json
import logging
import queue
import sys
import threading
from collections.abc import AsyncIterator, Callable
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, cast

from happyclaw.infra.sidecar import protocol
from happyclaw.infra.sidecar.protocol import CancelFrame, ProtocolError, RequestFrame
from happyclaw.infra.sidecar.runtime import SidecarRuntime

logger = logging.getLogger(__name__)

#: Emit one protocol frame; awaiting it is how backpressure reaches the harness.
Emit = Callable[[dict[str, Any]], Any]

_APPROVE_TOKEN = "approve"
_REJECT_TOKEN = "reject"


class SidecarTurnError(RuntimeError):
    """A turn that ends with a client-visible ``error_code``."""

    def __init__(self, code: str, message: str) -> None:
        super().__init__(message)
        self.code = code
        self.message = message


@dataclass
class _Approval:
    payload: dict[str, Any]
    action_count: int
    approve_label: str
    reject_label: str


@dataclass
class _PendingApproval:
    event: asyncio.Event = field(default_factory=asyncio.Event)
    choice: str = ""


class SidecarApp:
    """Protocol state machine, independent of stdio so it stays unit-testable."""

    def __init__(self, runtime: SidecarRuntime, emit: Emit) -> None:
        self._runtime = runtime
        self._emit = emit
        self._turns: dict[str, asyncio.Task[None]] = {}
        self._turn_threads: dict[str, tuple[str, str]] = {}
        self._approvals: dict[str, _PendingApproval] = {}
        self._locale = "zh"

    # ------------------------------------------------------------------
    # Inbound
    # ------------------------------------------------------------------

    async def handle_line(self, line: str) -> None:
        try:
            frame = protocol.parse_frame(line)
        except ProtocolError as exc:
            logger.warning("dropping malformed frame: %s", exc)
            return
        if frame is None:
            return
        if isinstance(frame, CancelFrame):
            self.cancel(frame)
            return

        pending = self._approvals.get(frame.id)
        if pending is not None:
            # Approval reply: unblock the paused turn. The protocol answers the
            # reply id immediately; the turn keeps streaming on its own id.
            pending.choice = frame.text
            pending.event.set()
            await self._emit(protocol.finished(frame.id))
            return

        thread_id = frame.thread_id or _new_thread_id()
        self._turn_threads[frame.id] = (frame.agent_id, thread_id)
        task = asyncio.create_task(
            self._run_turn(frame, thread_id),
            name=f"sidecar-turn-{frame.id}",
        )
        self._turns[frame.id] = task
        task.add_done_callback(
            cast("Callable[[Any], None]", lambda _t, turn_id=frame.id: self._forget(turn_id))
        )

    def cancel(self, frame: CancelFrame) -> None:
        meta = self._turn_threads.get(frame.id)
        if meta is not None:
            self._runtime.cancel(*meta)
        task = self._turns.get(frame.id)
        if task is not None:
            task.cancel()

    def _forget(self, turn_id: str) -> None:
        self._turns.pop(turn_id, None)
        self._turn_threads.pop(turn_id, None)

    # ------------------------------------------------------------------
    # Turn execution
    # ------------------------------------------------------------------

    async def _run_turn(self, frame: RequestFrame, thread_id: str) -> None:
        seq = 0
        await self._emit(protocol.started(frame.id))
        try:
            await self._runtime.wait_ready()
            self._locale = self._runtime.locale
            request = self._runtime.turn_request(frame.agent_id, thread_id, frame.text, frame.model)
            source = self._runtime.stream(frame.agent_id, request)
            tool_names: dict[int, str] = {}
            tool_started: set[int] = set()

            while True:
                seq, approval = await self._drain(source, frame.id, seq, tool_names, tool_started)
                if approval is None:
                    break
                pending = self._approvals.setdefault(
                    approval.payload["approval_id"], _PendingApproval()
                )
                await self._emit(
                    protocol.chunk(
                        frame.id,
                        seq,
                        protocol.KIND_APPROVAL_REQUEST,
                        approval=approval.payload,
                    )
                )
                seq += 1
                try:
                    await pending.event.wait()
                finally:
                    self._approvals.pop(approval.payload["approval_id"], None)
                decisions = _decisions_for(approval, pending.choice)
                source = self._runtime.resume(frame.agent_id, thread_id, decisions)

            await self._emit(protocol.finished(frame.id))
        except asyncio.CancelledError:
            await self._emit(protocol.failed(frame.id, "CANCELLED", "turn cancelled"))
            raise
        except SidecarTurnError as exc:
            await self._emit(protocol.failed(frame.id, exc.code, exc.message))
        except Exception as exc:  # noqa: BLE001 - never let one turn kill the process
            logger.exception("sidecar turn failed id=%s", frame.id)
            code, message = _error_of(exc)
            await self._emit(protocol.failed(frame.id, code, message))

    async def _drain(
        self,
        source: AsyncIterator[dict[str, Any]],
        turn_id: str,
        seq: int,
        tool_names: dict[int, str],
        tool_started: set[int],
    ) -> tuple[int, _Approval | None]:
        """Forward harness chunks until the stream ends or pauses for approval."""
        async for chunk in source:
            ctype = str(chunk.get("type") or "")
            if ctype == "token":
                content = str(chunk.get("content") or "")
                if content:
                    await self._emit(protocol.chunk(turn_id, seq, protocol.KIND_TEXT, content))
                    seq += 1
            elif ctype == "reasoning":
                content = str(chunk.get("content") or "")
                if content:
                    await self._emit(protocol.chunk(turn_id, seq, protocol.KIND_THINKING, content))
                    seq += 1
            elif ctype == "tool_call_chunk":
                # Names arrive in fragments; announce the tool once its args
                # begin, mirroring `stream_project._tool_start`.
                index = int(chunk.get("index") or 0)
                fragment = str(chunk.get("name") or "")
                if fragment:
                    tool_names[index] = tool_names.get(index, "") + fragment
                if chunk.get("args") and index not in tool_started and tool_names.get(index):
                    tool_started.add(index)
                    await self._emit(
                        protocol.chunk(turn_id, seq, protocol.KIND_TOOL_CALL, tool_names[index])
                    )
                    seq += 1
            elif ctype == "hitl_required":
                return seq, self._approval_from(chunk.get("request"))
            elif ctype == "error":
                raise SidecarTurnError(
                    str(chunk.get("error_code") or "SIDECAR_TURN_FAILED"),
                    str(chunk.get("message") or "turn failed"),
                )
        return seq, None

    # ------------------------------------------------------------------
    # Approval
    # ------------------------------------------------------------------

    def _approval_from(self, raw: Any) -> _Approval:
        from happyclaw.i18n import tr
        from happyclaw.infra.gateway.hitl.format import (
            format_hitl_card,
            normalize_hitl_request,
            parse_action_requests,
        )
        from happyclaw.infra.utils.ulid import new_ulid

        request = normalize_hitl_request(raw)
        actions = parse_action_requests(request)
        approval_id = new_ulid()
        approve = tr("slash.hitl.option_approve", self._locale)
        reject = tr("slash.hitl.option_reject", self._locale)
        return _Approval(
            payload={
                "approval_id": approval_id,
                "question": format_hitl_card(actions, pending_id=approval_id, locale=self._locale),
                "options": [approve, reject],
                "default_option": reject,
                # The Rust host republishes this verbatim as the dashboard's
                # `hitl_required` request, so the approval card can render the
                # same action list the Python dashboard shows.
                "request": {**request, "pending_id": approval_id},
            },
            action_count=max(1, len(actions)),
            approve_label=approve,
            reject_label=reject,
        )

    # ------------------------------------------------------------------
    # Shutdown
    # ------------------------------------------------------------------

    async def drain_turns(self) -> None:
        """Await every in-flight turn (used by shutdown and by tests)."""
        for task in list(self._turns.values()):
            with contextlib.suppress(BaseException):
                await task

    async def shutdown(self) -> None:
        tasks = list(self._turns.values())
        for task in tasks:
            task.cancel()
        await self.drain_turns()
        self._turns.clear()
        self._turn_threads.clear()
        await self._runtime.close()


def _decisions_for(approval: _Approval, choice: str) -> list[dict[str, Any]]:
    """Map the host's chosen option onto harness HITL decisions."""
    picked = choice.strip()
    rejected = picked in {approval.reject_label, _REJECT_TOKEN, "拒绝", "deny"}
    if rejected:
        return [
            {"type": _REJECT_TOKEN, "message": picked or approval.reject_label}
            for _ in range(approval.action_count)
        ]
    return [{"type": _APPROVE_TOKEN} for _ in range(approval.action_count)]


def _new_thread_id() -> str:
    from happyclaw.infra.utils.ulid import new_ulid

    return new_ulid()


def _error_of(exc: BaseException) -> tuple[str, str]:
    code = getattr(exc, "code", None)
    value = getattr(code, "value", None)
    if isinstance(value, str) and value:
        return value, str(exc)
    if isinstance(code, str) and code:
        return code, str(exc)
    return "SIDECAR_TURN_FAILED", str(exc) or exc.__class__.__name__


# ----------------------------------------------------------------------
# stdio wiring
# ----------------------------------------------------------------------


class OutputChannel:
    """Write frames on a dedicated thread so stdout backpressure never blocks."""

    def __init__(self, stream: Any = None, *, capacity: int = 64) -> None:
        self._stream = stream if stream is not None else sys.stdout
        self._queue: queue.Queue[str | None] = queue.Queue(maxsize=capacity)
        self._thread = threading.Thread(target=self._pump, name="sidecar-stdout", daemon=True)
        self._thread.start()

    async def emit(self, payload: dict[str, Any]) -> None:
        line = json.dumps(payload, ensure_ascii=False, separators=(",", ":"))
        await asyncio.to_thread(self._queue.put, line)

    def close(self) -> None:
        with contextlib.suppress(queue.Full):
            self._queue.put_nowait(None)
        self._thread.join(timeout=5)

    def _pump(self) -> None:
        while True:
            line = self._queue.get()
            if line is None:
                return
            try:
                self._stream.write(line + "\n")
                self._stream.flush()
            except (BrokenPipeError, ValueError):
                return


def _start_stdin_reader(
    loop: asyncio.AbstractEventLoop,
    inbox: asyncio.Queue[str | None],
    stream: Any = None,
) -> threading.Thread:
    source = stream if stream is not None else sys.stdin

    def run() -> None:
        try:
            for line in source:
                loop.call_soon_threadsafe(inbox.put_nowait, line)
        finally:
            loop.call_soon_threadsafe(inbox.put_nowait, None)

    thread = threading.Thread(target=run, name="sidecar-stdin", daemon=True)
    thread.start()
    return thread


async def run_sidecar(home: Path | None = None) -> int:
    """Serve the protocol until the host closes stdin."""
    runtime = SidecarRuntime(home)
    channel = OutputChannel()
    app = SidecarApp(runtime, channel.emit)

    await channel.emit(protocol.ready_frame())
    boot = asyncio.create_task(runtime.boot(), name="sidecar-boot")

    loop = asyncio.get_running_loop()
    inbox: asyncio.Queue[str | None] = asyncio.Queue()
    _start_stdin_reader(loop, inbox)
    try:
        while True:
            line = await inbox.get()
            if line is None:
                break
            await app.handle_line(line)
    finally:
        await app.shutdown()
        if not boot.done():
            boot.cancel()
        with contextlib.suppress(BaseException):
            await boot
        channel.close()
    return 0
