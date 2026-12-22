#!/usr/bin/env python3
"""Reference implementation of the HappyClaw sidecar protocol (v1).

This file is a **test fixture**, not the production sidecar. It exists so the Rust
supervisor's behaviour (handshake, streaming, cancel, crash, bad line, bad seq,
timeout, backpressure) can be verified without the vendored
`happyclaw-harness` wheels.

Protocol: one JSON object per line on stdin/stdout.

    {"type":"request","id":"…","agent_id":"…","text":"…","deadline_ms":…}
    {"type":"response","id":"…","ok":true,"phase":"started"}
    {"type":"chunk","id":"…","seq":0,"kind":"text","delta":"…"}
    {"type":"response","id":"…","ok":true,"phase":"finished"}
    {"type":"cancel","id":"…","reason":"user"}

Modes (``--mode``):

* ``echo`` (default) — stream the request text back in fixed-size deltas.
* ``slow``           — same, but 200 ms between deltas.
* ``never-ready``    — sleep forever before the handshake (handshake timeout test).
* ``bad-seq``        — send ``seq`` 5 before 0 (non-monotonic seq test).
* ``garbage``        — print a non-JSON line after the handshake.
* ``fail``           — answer with ``ok:false``/``PROVIDER_AUTH``.
* ``approval``       — emit an ``approval_request`` chunk, then wait for the reply.
* ``silent``         — accept the request and never answer (per-turn timeout test).

``--health`` exits 0 immediately, which is what ``hc doctor`` probes.
"""

from __future__ import annotations

import argparse
import json
import sys
import time


def emit(payload: dict) -> None:
    sys.stdout.write(json.dumps(payload, ensure_ascii=False))
    sys.stdout.write("\n")
    sys.stdout.flush()


def read_line() -> dict | None:
    line = sys.stdin.readline()
    if not line:
        return None
    line = line.strip()
    if not line:
        return {}
    try:
        return json.loads(line)
    except json.JSONDecodeError:
        return {}


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--health", action="store_true")
    parser.add_argument("--mode", default="echo")
    parser.add_argument("--chunk-size", type=int, default=4)
    args = parser.parse_args()

    if args.health:
        return 0

    if args.mode == "never-ready":
        time.sleep(3600)
        return 0

    emit({"type": "response", "id": "__ready__", "ok": True, "phase": "started"})

    if args.mode == "garbage":
        sys.stdout.write("this is not json\n")
        sys.stdout.flush()

    while True:
        frame = read_line()
        if frame is None:
            return 0
        if not frame:
            continue
        kind = frame.get("type")
        if kind == "cancel":
            emit(
                {
                    "type": "response",
                    "id": frame.get("id", ""),
                    "ok": False,
                    "phase": "finished",
                    "error": {"code": "CANCELLED", "message": "cancelled"},
                }
            )
            continue
        if kind != "request":
            continue

        request_id = str(frame.get("id", ""))
        text = str(frame.get("text", ""))
        emit({"type": "response", "id": request_id, "ok": True, "phase": "started"})

        if args.mode == "silent":
            continue
        if args.mode == "fail":
            emit(
                {
                    "type": "response",
                    "id": request_id,
                    "ok": False,
                    "phase": "finished",
                    "error": {"code": "PROVIDER_AUTH", "message": "invalid api key"},
                }
            )
            continue
        if args.mode == "approval":
            emit(
                {
                    "type": "chunk",
                    "id": request_id,
                    "seq": 0,
                    "kind": "approval_request",
                    "approval": {
                        "approval_id": f"{request_id}-approval",
                        "question": "允许执行吗？",
                        "options": ["允许", "拒绝"],
                        "default_option": "拒绝",
                    },
                }
            )
            continue

        seq = 0
        if args.mode == "bad-seq":
            emit(
                {
                    "type": "chunk",
                    "id": request_id,
                    "seq": 5,
                    "kind": "text",
                    "delta": "x",
                }
            )
        size = max(1, args.chunk_size)
        for offset in range(0, len(text), size):
            emit(
                {
                    "type": "chunk",
                    "id": request_id,
                    "seq": seq,
                    "kind": "text",
                    "delta": text[offset : offset + size],
                }
            )
            seq += 1
            if args.mode == "slow":
                time.sleep(0.2)
        emit({"type": "response", "id": request_id, "ok": True, "phase": "finished"})


if __name__ == "__main__":
    raise SystemExit(main())
