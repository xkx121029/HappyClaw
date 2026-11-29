"""Python sidecar for the Rust host (protocol v1, NDJSON over stdio).

The Rust host owns HTTP, WebSocket, auth and storage; this process owns turn
execution (``happyclaw-harness`` and the vendored runtime libraries). Entry
point: ``python -m happyclaw.infra.sidecar`` — a long-lived process that also
answers ``--health`` for ``hc doctor``.
"""

from __future__ import annotations

__all__ = ["main"]


def main(argv: list[str] | None = None) -> int:
    """Process entry point. ``--health`` must stay cheap: no heavy imports."""
    import json
    import sys

    args = list(sys.argv[1:] if argv is None else argv)
    if "--health" in args:
        sys.stdout.write(json.dumps({"ok": True}) + "\n")
        sys.stdout.flush()
        return 0

    import asyncio

    from happyclaw.infra.sidecar.app import run_sidecar

    return asyncio.run(run_sidecar())
