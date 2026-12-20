"""Merge: L2 writes land on ``evolution/auto`` and only on a clean repository."""

from __future__ import annotations

import shutil
import subprocess
from pathlib import Path

import pytest

from happyclaw.infra.errors import ErrorCode, HappyClawError
from happyclaw.infra.evolution.merge import RepoMerger

pytestmark = pytest.mark.skipif(
    shutil.which("git") is None, reason="git is required for the L2 merge tests"
)

PATCH = """diff --git a/notes.txt b/notes.txt
--- a/notes.txt
+++ b/notes.txt
@@ -1 +1,2 @@
 one
+two
"""


def _git(root: Path, *args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["git", *args], cwd=str(root), capture_output=True, text=True, check=True
    )


def _repo(tmp_path: Path) -> Path:
    root = tmp_path / "repo"
    root.mkdir()
    _git(root, "init", "-q")
    _git(root, "config", "user.email", "evolution@example.test")
    _git(root, "config", "user.name", "evolution")
    (root / "notes.txt").write_text("one\n", encoding="utf-8")
    _git(root, "add", "-A")
    _git(root, "commit", "-q", "-m", "init")
    return root


def test_merge_applies_on_auto_branch(tmp_path: Path) -> None:
    root = _repo(tmp_path)

    result = RepoMerger(root=root).merge(PATCH)

    assert result["applied"] is True
    assert result["branch"] == "evolution/auto"
    assert (root / "notes.txt").read_text(encoding="utf-8") == "one\ntwo\n"
    branch = _git(root, "rev-parse", "--abbrev-ref", "HEAD").stdout.strip()
    assert branch == "evolution/auto"


def test_dirty_repository_blocks_the_merge(tmp_path: Path) -> None:
    root = _repo(tmp_path)
    (root / "dirty.txt").write_text("wip\n", encoding="utf-8")

    with pytest.raises(HappyClawError) as excinfo:
        RepoMerger(root=root).merge(PATCH)

    assert excinfo.value.code == ErrorCode.EVOLUTION_MERGE_BLOCKED
    assert (root / "notes.txt").read_text(encoding="utf-8") == "one\n"
    branch = _git(root, "rev-parse", "--abbrev-ref", "HEAD").stdout.strip()
    assert branch != "evolution/auto"


def test_invalid_patch_is_reversed(tmp_path: Path) -> None:
    root = _repo(tmp_path)
    broken = PATCH.replace(" one\n", " missing\n")

    with pytest.raises(HappyClawError):
        RepoMerger(root=root).merge(broken)

    assert (root / "notes.txt").read_text(encoding="utf-8") == "one\n"


def test_empty_patch_is_rejected(tmp_path: Path) -> None:
    with pytest.raises(HappyClawError) as excinfo:
        RepoMerger(root=_repo(tmp_path)).merge("  \n")
    assert excinfo.value.code == ErrorCode.EVOLUTION_MERGE_BLOCKED
