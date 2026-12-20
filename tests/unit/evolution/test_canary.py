"""Canary: health probe success, early exit and timeout."""

from __future__ import annotations

from pathlib import Path
from typing import Any

from happyclaw.infra.evolution.canary import CanaryRunner


class FakeProc:
    def __init__(self, code: int | None = None) -> None:
        self._code = code
        self.returncode = code

    def poll(self) -> int | None:
        return self._code

    def terminate(self) -> None:
        return None

    def wait(self, timeout: int | None = None) -> int:
        return 0

    def kill(self) -> None:
        return None


def _probe(value: bool) -> Any:
    async def probe(port: int) -> bool:
        return value

    return probe


def _artifact(tmp_path: Path) -> Path:
    path = tmp_path / "demo-1.0.0-py3-none-any.whl"
    path.write_bytes(b"wheel")
    return path


async def test_canary_ok(tmp_path: Path) -> None:
    runner = CanaryRunner(
        timeout_s=5, spawn=lambda artifact, port: FakeProc(None), probe=_probe(True)
    )
    result = await runner.check(_artifact(tmp_path), port=1234)
    assert result.ok is True
    assert result.port == 1234


async def test_canary_early_exit(tmp_path: Path) -> None:
    runner = CanaryRunner(
        timeout_s=5, spawn=lambda artifact, port: FakeProc(1), probe=_probe(False)
    )
    result = await runner.check(_artifact(tmp_path), port=1234)
    assert result.ok is False
    assert "提前退出" in result.detail


async def test_canary_timeout(tmp_path: Path) -> None:
    runner = CanaryRunner(
        timeout_s=1, spawn=lambda artifact, port: FakeProc(None), probe=_probe(False)
    )
    result = await runner.check(_artifact(tmp_path), port=1234)
    assert result.ok is False
    assert "超时" in result.detail
