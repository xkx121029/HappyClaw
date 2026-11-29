"""Wire contract of the Python sidecar (NDJSON v1)."""

from __future__ import annotations

import json

import pytest

from happyclaw.infra.sidecar import protocol


def test_handshake_carries_the_protocol_version() -> None:
    frame = protocol.ready_frame()
    assert frame == {
        "type": "response",
        "id": "__ready__",
        "ok": True,
        "phase": "started",
        "protocol": protocol.PROTOCOL_VERSION,
    }


def test_request_frame_parses_and_defaults_optionals() -> None:
    frame = protocol.parse_frame(
        json.dumps({"type": "request", "id": "t1", "agent_id": "a1", "text": "hi"})
    )
    assert isinstance(frame, protocol.RequestFrame)
    assert frame.thread_id is None
    assert frame.model is None
    assert frame.deadline_ms is None


def test_request_frame_keeps_thread_and_model() -> None:
    frame = protocol.parse_frame(
        json.dumps(
            {
                "type": "request",
                "id": "t1",
                "agent_id": "a1",
                "text": "hi",
                "thread_id": "th1",
                "model": "m1",
                "deadline_ms": 5000,
            }
        )
    )
    assert isinstance(frame, protocol.RequestFrame)
    assert (frame.thread_id, frame.model, frame.deadline_ms) == ("th1", "m1", 5000)


def test_cancel_frame_is_recognised() -> None:
    frame = protocol.parse_frame('{"type":"cancel","id":"t1","reason":"user"}')
    assert isinstance(frame, protocol.CancelFrame)
    assert frame.id == "t1"
    assert frame.reason == "user"


def test_blank_line_and_foreign_types_are_ignored() -> None:
    assert protocol.parse_frame("") is None
    assert protocol.parse_frame("   ") is None
    assert protocol.parse_frame('{"type":"response","id":"x"}') is None


@pytest.mark.parametrize(
    "line",
    [
        "not json",
        "[]",
        '{"type":"request","agent_id":"a","text":"x"}',
        '{"type":"request","id":"t","text":"x"}',
        '{"type":"request","id":"t","agent_id":"a"}',
        '{"type":"cancel"}',
    ],
)
def test_malformed_frames_raise_protocol_error(line: str) -> None:
    with pytest.raises(protocol.ProtocolError):
        protocol.parse_frame(line)


def test_chunk_omits_empty_payload_fields() -> None:
    frame = protocol.chunk("t1", 0, protocol.KIND_TEXT, "hi")
    assert frame == {"type": "chunk", "id": "t1", "seq": 0, "kind": "text", "delta": "hi"}

    approval = protocol.chunk(
        "t1",
        1,
        protocol.KIND_APPROVAL_REQUEST,
        approval={"approval_id": "a1", "question": "q"},
    )
    assert "delta" not in approval
    assert approval["approval"]["approval_id"] == "a1"


def test_failure_frame_shape() -> None:
    frame = protocol.failed("t1", "CANCELLED", "stop")
    assert frame["ok"] is False
    assert frame["phase"] == "finished"
    assert frame["error"] == {"code": "CANCELLED", "message": "stop"}
