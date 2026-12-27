"""Install-root wipe keeps the running virtualenv."""

from __future__ import annotations

import os
from pathlib import Path

import pytest

from happyclaw.infra.utils.install_reset import (
    InstallResetError,
    partition_install_root,
    wipe_happyclaw_state,
)

posix_only = pytest.mark.skipif(os.name != "posix", reason="symlink semantics")


def test_wipe_removes_state_and_keeps_named_runtime(tmp_path: Path) -> None:
    root = tmp_path / ".happyclaw"
    (root / "agents").mkdir(parents=True)
    (root / "happyclaw.db").write_text("db", encoding="utf-8")
    (root / "venv" / "bin").mkdir(parents=True)
    (root / "venv" / "bin" / "happyclaw").write_text("x", encoding="utf-8")
    (root / "bin").mkdir()

    removed, kept = wipe_happyclaw_state(root)
    assert {path.name for path in removed} == {"agents", "happyclaw.db"}
    assert {path.name for path in kept} == {"bin", "venv"}
    assert (root / "venv" / "bin" / "happyclaw").is_file()
    assert not (root / "agents").exists()


@posix_only
def test_wipe_unlinks_symlink_without_following(tmp_path: Path) -> None:
    root = tmp_path / ".happyclaw"
    outside = tmp_path / "outside"
    outside.mkdir()
    (outside / "keep.txt").write_text("stay", encoding="utf-8")
    root.mkdir()
    (root / "link-out").symlink_to(outside)

    wipe_happyclaw_state(root)
    assert not (root / "link-out").exists()
    assert (outside / "keep.txt").is_file()


def test_wipe_keeps_directory_that_holds_this_interpreter(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    root = tmp_path / ".happyclaw"
    custom = root / "custom-runtime"
    custom.mkdir(parents=True)
    (root / "happyclaw.db").write_text("db", encoding="utf-8")
    monkeypatch.setattr("happyclaw.infra.utils.install_reset.sys.prefix", str(custom))

    _removed, kept = wipe_happyclaw_state(root)
    assert custom in kept
    assert not (root / "happyclaw.db").exists()


def test_partition_refuses_when_root_is_the_prefix(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr("happyclaw.infra.utils.install_reset.sys.prefix", str(tmp_path))
    with pytest.raises(InstallResetError, match="install.sh"):
        partition_install_root(tmp_path)


def test_missing_root_is_empty(tmp_path: Path) -> None:
    assert partition_install_root(tmp_path / "missing") == ([], [])
