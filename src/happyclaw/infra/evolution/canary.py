"""Start a candidate build in isolation and probe its health.

The canary is intentionally shallow: install the wheel into a throwaway target
directory, boot it on a free port, wait for ``/api/health``. If it cannot boot,
the artifact is rejected before anything is promoted.
"""

from __future__ import annotations

import asyncio
import os
import socket
import subprocess
import sys
import tempfile
import time
from collections.abc import Awaitable, Callable
from dataclasses import dataclass
from pathlib import Path
from typing import Any

SpawnFn = Callable[[Path, int], subprocess.Popen[Any]]
ProbeFn = Callable[[int], Awaitable[bool]]


def free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as sock:
        sock.bind(("127.0.0.1", 0))
        return int(sock.getsockname()[1])


@dataclass(frozen=True)
class CanaryResult:
    ok: bool
    detail: str
    port: int
    duration_ms: int

    def to_dict(self) -> dict[str, Any]:
        return {
            "ok": self.ok,
            "detail": self.detail,
            "port": self.port,
            "duration_ms": self.duration_ms,
        }


def _default_spawn(artifact: Path, port: int) -> subprocess.Popen[Any]:
    site = Path(tempfile.mkdtemp(prefix="happyclaw-canary-"))
    subprocess.run(  # noqa: S603 - fixed command, shell=False
        [
            sys.executable,
            "-m",
            "pip",
            "install",
            "--no-deps",
            "--target",
            str(site),
            str(artifact),
        ],
        check=True,
        capture_output=True,
        timeout=300,
    )
    env = dict(os.environ)
    env["PYTHONPATH"] = str(site) + os.pathsep + env.get("PYTHONPATH", "")
    env["HAPPYCLAW_HOME"] = str(site / "home")
    return subprocess.Popen(  # noqa: S603 - fixed command, shell=False
        [
            sys.executable,
            "-m",
            "happyclaw",
            "run",
            "--host",
            "127.0.0.1",
            "--port",
            str(port),
        ],
        env=env,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )


async def _default_probe(port: int) -> bool:
    import httpx

    try:
        async with httpx.AsyncClient(timeout=2.0) as client:
            response = await client.get(f"http://127.0.0.1:{port}/api/health")
        return response.status_code == 200
    except Exception:  # noqa: BLE001 - any failure means "not ready yet"
        return False


class CanaryRunner:
    def __init__(
        self,
        *,
        timeout_s: int = 120,
        clock: Callable[[], float] = time.time,
        spawn: SpawnFn | None = None,
        probe: ProbeFn | None = None,
    ) -> None:
        self._timeout_s = max(int(timeout_s), 1)
        self._clock = clock
        self._spawn = spawn or _default_spawn
        self._probe = probe or _default_probe

    async def check(self, artifact: Path, *, port: int | None = None) -> CanaryResult:
        target_port = port or free_port()
        started = time.monotonic()
        proc: subprocess.Popen[Any] | None = None
        try:
            proc = await asyncio.to_thread(self._spawn, artifact, target_port)
            deadline = started + self._timeout_s
            while time.monotonic() < deadline:
                if await self._probe(target_port):
                    return CanaryResult(
                        ok=True,
                        detail="health ok",
                        port=target_port,
                        duration_ms=int((time.monotonic() - started) * 1000),
                    )
                if proc.poll() is not None:
                    return CanaryResult(
                        ok=False,
                        detail=f"进程提前退出（exit={proc.returncode}）",
                        port=target_port,
                        duration_ms=int((time.monotonic() - started) * 1000),
                    )
                await asyncio.sleep(1)
            return CanaryResult(
                ok=False,
                detail=f"健康检查超时（>{self._timeout_s}s）",
                port=target_port,
                duration_ms=int((time.monotonic() - started) * 1000),
            )
        except Exception as exc:  # noqa: BLE001 - report, never raise
            return CanaryResult(
                ok=False,
                detail=f"{type(exc).__name__}: {exc}",
                port=target_port,
                duration_ms=int((time.monotonic() - started) * 1000),
            )
        finally:
            if proc is not None and proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=10)
                except subprocess.TimeoutExpired:  # pragma: no cover - stubborn child
                    proc.kill()


__all__ = ["CanaryResult", "CanaryRunner", "free_port"]
