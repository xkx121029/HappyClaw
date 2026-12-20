"""Merge an approved sandbox patch into the real repository.

Only L2 and above may write to the source repository, and only when it is a
clean git worktree. The merge always lands on the dedicated ``evolution/auto``
branch; a failed apply is reversed so the worktree is left untouched.
"""

from __future__ import annotations

import re
import subprocess
from collections.abc import Callable
from pathlib import Path
from typing import Any

from happyclaw.infra.errors import ErrorCode, HappyClawError
from happyclaw.infra.evolution.flags import code_lab_root

DEFAULT_BRANCH = "evolution/auto"

Runner = Callable[..., "subprocess.CompletedProcess[bytes]"]


def _blocked(message: str) -> HappyClawError:
    return HappyClawError(
        ErrorCode.EVOLUTION_MERGE_BLOCKED, message, details={"reason": message}
    )


class RepoMerger:
    """Apply a unified diff to ``evolution/auto`` under strict preconditions."""

    def __init__(
        self,
        *,
        root: Path | str | None = None,
        branch: str = DEFAULT_BRANCH,
        runner: Runner | None = None,
    ) -> None:
        raw = root if root is not None else code_lab_root()
        self._root = Path(raw).expanduser() if raw is not None else None
        self._branch = branch or DEFAULT_BRANCH
        self._run = runner or subprocess.run

    def merge(self, patch_text: str) -> dict[str, Any]:
        if not (patch_text or "").strip():
            raise _blocked("补丁为空，没有可合并的改动")
        root = self._require_repo()
        self._require_clean(root)
        self._checkout_branch(root)
        payload = self._adapt_eol(root, patch_text)
        self._git(root, "apply", "--check", "-", input=payload)
        self._git(root, "apply", "-", input=payload)
        commit = self._commit(root)
        return {
            "branch": self._branch,
            "applied": True,
            "commit": commit,
        }

    # -- internals --------------------------------------------------------

    def _adapt_eol(self, root: Path, patch_text: str) -> str:
        """Match the patch's line endings to the checked-out files.

        The sandbox always writes LF, while a Windows checkout often holds CRLF
        (``core.autocrlf=true``). Git compares bytes, so the patch has to follow
        the worktree; the index is normalised by ``git add`` afterwards.
        """
        normalized = patch_text.replace("\r\n", "\n")
        targets = re.findall(r"^\+\+\+ b/(.+)$", normalized, flags=re.MULTILINE)
        for relative in targets:
            try:
                data = (root / relative.strip()).read_bytes()
            except OSError:
                continue
            if b"\r\n" in data:
                return normalized.replace("\n", "\r\n")
        return normalized

    def _require_repo(self) -> Path:
        if self._root is None:
            raise _blocked("未配置可合并的仓库（设置 HAPPYCLAW_EVOLUTION_CODE_ROOT）")
        root = self._root.resolve()
        if not root.is_dir() or not (root / ".git").exists():
            raise _blocked(f"不是 git 仓库：{root}")
        return root

    def _require_clean(self, root: Path) -> None:
        status = self._git(root, "status", "--porcelain").stdout or ""
        if status.strip():
            raise _blocked("仓库有未提交改动，L2 自动合并已降级为人工合并")

    def _checkout_branch(self, root: Path) -> None:
        current = (self._git(root, "rev-parse", "--abbrev-ref", "HEAD").stdout or "").strip()
        if current == self._branch:
            return
        existing = self._git(
            root, "rev-parse", "--verify", f"refs/heads/{self._branch}", check=False
        )
        if existing.returncode == 0:
            self._git(root, "checkout", self._branch)
        else:
            self._git(root, "checkout", "-b", self._branch)

    def _commit(self, root: Path) -> str | None:
        """Best-effort commit: keep the patch even when git identity is unset."""
        self._git(root, "add", "-A")
        result = self._git(
            root,
            "commit",
            "-m",
            "evolution: apply sandbox patch",
            check=False,
        )
        if result.returncode != 0:
            return None
        head = self._git(root, "rev-parse", "HEAD", check=False)
        return (head.stdout or "").strip() or None

    def _git(
        self,
        root: Path,
        *args: str,
        input: str | None = None,
        check: bool = True,
    ) -> subprocess.CompletedProcess[str]:
        command = ["git", *args]
        if args and args[0] == "apply":
            # The sandbox writes LF files; a machine-wide ``core.autocrlf`` must
            # not rewrite the patch out from under ``git apply``.
            command = [
                "git",
                "-c",
                "core.autocrlf=false",
                "-c",
                "core.safecrlf=false",
                *args,
            ]
        result = self._run(
            command,
            cwd=str(root),
            input=input.encode("utf-8") if input is not None else None,
            capture_output=True,
        )
        stdout = (result.stdout or b"").decode("utf-8", errors="replace")
        stderr = (result.stderr or b"").decode("utf-8", errors="replace")
        if check and result.returncode != 0:
            detail = (stderr or stdout).strip()[:400]
            if args and args[0] == "apply":
                self._reverse(root, input)
            raise _blocked(f"git {' '.join(args)} 失败：{detail}")
        return subprocess.CompletedProcess(result.args, result.returncode, stdout, stderr)

    def _reverse(self, root: Path, patch_text: str | None) -> None:
        if not patch_text:
            return
        # Patch bytes go through stdin verbatim: text mode would turn LF into
        # CRLF on Windows and make ``git apply`` reject its own patch.
        self._run(
            ["git", "-c", "core.autocrlf=false", "apply", "-R", "-"],
            cwd=str(root),
            input=patch_text.encode("utf-8"),
            capture_output=True,
        )


__all__ = ["DEFAULT_BRANCH", "RepoMerger"]
