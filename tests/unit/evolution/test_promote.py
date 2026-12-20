"""Promote: version staging, symlink switch and pointer rollback."""

from __future__ import annotations

import sys
from pathlib import Path

import pytest

from happyclaw.infra.evolution.promote import Promoter
from happyclaw.infra.utils.paths import PathLayout


def _artifact(tmp_path: Path, version: str) -> Path:
    path = tmp_path / f"demo-{version}-py3-none-any.whl"
    path.write_bytes(b"wheel")
    return path


@pytest.mark.skipif(
    sys.platform.startswith("win"), reason="symlinks need extra privileges on Windows"
)
def test_linux_stage_promote_rollback(tmp_path: Path) -> None:
    ticks = iter([100, 200, 300, 400])
    promoter = Promoter(
        paths=PathLayout(tmp_path / "home"),
        platform="linux",
        clock=lambda: next(ticks),
    )
    promoter.stage(_artifact(tmp_path, "1.0.0"), version="1.0.0", job_id="j1")
    promoter.promote("1.0.0")
    assert promoter.current() == "1.0.0"

    promoter.stage(_artifact(tmp_path, "1.1.0"), version="1.1.0", job_id="j2")
    promoter.promote("1.1.0")
    assert promoter.current() == "1.1.0"

    result = promoter.rollback()
    assert result["version"] == "1.0.0"
    assert promoter.current() == "1.0.0"


def test_windows_pointer(tmp_path: Path) -> None:
    promoter = Promoter(
        paths=PathLayout(tmp_path / "home"), platform="win32", clock=lambda: 100
    )
    promoter.stage(_artifact(tmp_path, "1.0.0"), version="1.0.0", job_id="j1")
    promoter.promote("1.0.0")
    assert promoter.current() == "1.0.0"

    promoter.stage(_artifact(tmp_path, "1.1.0"), version="1.1.0", job_id="j2")
    promoter.promote("1.1.0")
    assert promoter.current() == "1.1.0"

    result = promoter.rollback()
    assert result["version"] == "1.0.0"
    assert promoter.current() == "1.0.0"


def test_versions_marks_current(tmp_path: Path) -> None:
    promoter = Promoter(
        paths=PathLayout(tmp_path / "home"), platform="win32", clock=lambda: 100
    )
    promoter.stage(_artifact(tmp_path, "1.0.0"), version="1.0.0", job_id="j1")
    promoter.promote("1.0.0")
    versions = promoter.versions()
    assert [item["version"] for item in versions] == ["1.0.0"]
    assert versions[0]["current"] is True


def test_windows_rollback_to_named_version(tmp_path: Path) -> None:
    promoter = Promoter(
        paths=PathLayout(tmp_path / "home"), platform="win32", clock=lambda: 100
    )
    promoter.stage(_artifact(tmp_path, "1.0.0"), version="1.0.0", job_id="j1")
    promoter.promote("1.0.0")
    promoter.stage(_artifact(tmp_path, "1.1.0"), version="1.1.0", job_id="j2")
    promoter.promote("1.1.0")
    promoter.stage(_artifact(tmp_path, "1.2.0"), version="1.2.0", job_id="j3")
    promoter.promote("1.2.0")

    result = promoter.rollback("1.0.0")
    assert result["version"] == "1.0.0"
    assert promoter.current() == "1.0.0"

    with pytest.raises(FileNotFoundError):
        promoter.rollback("9.9.9")


@pytest.mark.skipif(
    sys.platform.startswith("win"), reason="symlinks need extra privileges on Windows"
)
def test_linux_rollback_to_named_version(tmp_path: Path) -> None:
    promoter = Promoter(
        paths=PathLayout(tmp_path / "home"), platform="linux", clock=lambda: 100
    )
    promoter.stage(_artifact(tmp_path, "1.0.0"), version="1.0.0", job_id="j1")
    promoter.promote("1.0.0")
    promoter.stage(_artifact(tmp_path, "1.1.0"), version="1.1.0", job_id="j2")
    promoter.promote("1.1.0")

    result = promoter.rollback("1.0.0")
    assert result["version"] == "1.0.0"
    assert result["previous"] == "1.1.0"
    assert promoter.current() == "1.0.0"
