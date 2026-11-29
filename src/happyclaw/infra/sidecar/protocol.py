"""NDJSON sidecar protocol v1 (wire contract: happyclaw-rs/docs/rewrite-plan.md §4).

One UTF-8 JSON object per line. ``stdout`` carries protocol frames only;
``stderr`` carries human logs and is never parsed by the host.

Host → sidecar: ``request`` (start a turn, or answer a pending approval) and
``cancel``. Sidecar → host: ``response`` (lifecycle) and ``chunk`` (ordered
output units, ``seq`` monotonic per ``id``).
"""

from __future__ import annotations

import json
from dataclasses import dataclass
from typing import Any

READY_ID = "__ready__"
PROTOCOL_VERSION = 1
MAX_LINE_BYTES = 8 * 1024 * 1024

#: Chunk kinds understood by the Rust host (``ChunkKind`` in hc-sidecar).
KIND_TEXT = "text"
KIND_THINKING = "thinking"
KIND_TOOL_CALL = "tool_call"
KIND_APPROVAL_REQUEST = "approval_request"


class ProtocolError(ValueError):
    """A frame that violates the contract; the host treats it as unrecoverable."""


@dataclass(frozen=True)
class RequestFrame:
    """Host → sidecar: start a turn, or answer the approval ``id`` names."""

    id: str
    agent_id: str
    text: str
    thread_id: str | None = None
    model: str | None = None
    deadline_ms: int | None = None


@dataclass(frozen=True)
class CancelFrame:
    """Host → sidecar: best-effort abort of one ``id``."""

    id: str
    reason: str | None = None


def parse_frame(line: str) -> RequestFrame | CancelFrame | None:
    """Parse one input line. ``None`` means "not addressed to this sidecar"."""
    if len(line.encode("utf-8")) > MAX_LINE_BYTES:
        raise ProtocolError("line exceeds the 8 MiB protocol limit")
    stripped = line.strip()
    if not stripped:
        return None
    try:
        raw = json.loads(stripped)
    except ValueError as exc:
        raise ProtocolError(f"invalid JSON: {exc}") from exc
    if not isinstance(raw, dict):
        raise ProtocolError("frame must be a JSON object")

    kind = raw.get("type")
    if kind == "cancel":
        frame_id = _require_id(raw)
        reason = raw.get("reason")
        return CancelFrame(id=frame_id, reason=reason if isinstance(reason, str) else None)
    if kind != "request":
        return None

    frame_id = _require_id(raw)
    agent_id = raw.get("agent_id")
    if not isinstance(agent_id, str) or not agent_id.strip():
        raise ProtocolError("request.agent_id is required")
    text = raw.get("text")
    if not isinstance(text, str):
        raise ProtocolError("request.text is required")
    thread_id = raw.get("thread_id")
    model = raw.get("model")
    deadline = raw.get("deadline_ms")
    return RequestFrame(
        id=frame_id,
        agent_id=agent_id.strip(),
        text=text,
        thread_id=thread_id if isinstance(thread_id, str) and thread_id.strip() else None,
        model=model if isinstance(model, str) and model.strip() else None,
        deadline_ms=deadline if isinstance(deadline, int) else None,
    )


def _require_id(raw: dict[str, Any]) -> str:
    frame_id = raw.get("id")
    if not isinstance(frame_id, str) or not frame_id.strip():
        raise ProtocolError("frame.id is required")
    return frame_id


# ----------------------------------------------------------------------
# Outbound frames
# ----------------------------------------------------------------------


def ready_frame() -> dict[str, Any]:
    """Startup handshake; the host waits for this before accepting turns."""
    return {
        "type": "response",
        "id": READY_ID,
        "ok": True,
        "phase": "started",
        "protocol": PROTOCOL_VERSION,
    }


def started(turn_id: str) -> dict[str, Any]:
    return {"type": "response", "id": turn_id, "ok": True, "phase": "started"}


def finished(frame_id: str) -> dict[str, Any]:
    return {"type": "response", "id": frame_id, "ok": True, "phase": "finished"}


def failed(frame_id: str, code: str, message: str) -> dict[str, Any]:
    return {
        "type": "response",
        "id": frame_id,
        "ok": False,
        "phase": "finished",
        "error": {"code": code, "message": message},
    }


def chunk(
    turn_id: str,
    seq: int,
    kind: str,
    delta: str | None = None,
    approval: dict[str, Any] | None = None,
) -> dict[str, Any]:
    frame: dict[str, Any] = {"type": "chunk", "id": turn_id, "seq": seq, "kind": kind}
    if delta is not None:
        frame["delta"] = delta
    if approval is not None:
        frame["approval"] = approval
    return frame
