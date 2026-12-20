"""Isolated code-iteration sandbox.

The sandbox copies a configured repository into ``~/.happyclaw/evolution/code/
<job_id>/work`` and only ever writes inside that copy. Checks are a fixed
allowlist of build commands; approval produces ``patch.diff`` and
``evidence.md`` next to the copy and never touches the source repository.
"""

from __future__ import annotations

import difflib
import os
import shutil
import subprocess
import sys
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

from happyclaw.infra.errors import ErrorCode, HappyClawError
from happyclaw.infra.evolution.artifact import inspect_artifact
from happyclaw.infra.evolution.flags import code_lab_enabled, code_lab_root
from happyclaw.infra.evolution.models import CodeJob
from happyclaw.infra.evolution.storage import JsonStore
from happyclaw.infra.evolution.targets import evolution_root
from happyclaw.infra.utils.paths import PathLayout
from happyclaw.infra.utils.ulid import new_ulid

IGNORED_DIRS = frozenset(
    {
        ".git",
        ".hg",
        ".svn",
        ".venv",
        "venv",
        "node_modules",
        "target",
        "dist",
        "build",
        ".mypy_cache",
        ".pytest_cache",
        ".ruff_cache",
        "__pycache__",
        ".idea",
        ".vscode",
        ".next",
        ".turbo",
    }
)
MAX_FILES = 20_000
MAX_TOTAL_BYTES = 500 * 1024 * 1024
MAX_FILE_BYTES = 256 * 1024
MAX_DIFF_BYTES = 200 * 1024
MAX_OUTPUT_BYTES = 64 * 1024
CHECK_TIMEOUT_S = 600
BUILD_TIMEOUT_S = 900
MAX_JOBS = 50

CHECKS: dict[str, list[str]] = {
    "pytest": [sys.executable, "-m", "pytest", "-q", "--maxfail=1"],
    "ruff": [sys.executable, "-m", "ruff", "check", "."],
    "tsc": ["npx", "--no-install", "tsc", "-b"],
    "vitest": ["npx", "--no-install", "vitest", "run", "--reporter=dot"],
}


def _now(clock: Callable[[], float]) -> int:
    return int(clock())


def _is_text(blob: bytes) -> bool:
    return b"\x00" not in blob[:8192]


def _clip(text: str, limit: int) -> str:
    if len(text) <= limit:
        return text
    return text[:limit] + f"\n…（已截断，共 {len(text)} 字符）"


class CodeLab:
    """Copy, edit, check and diff a repository without touching the original."""

    def __init__(
        self,
        *,
        paths: PathLayout,
        clock: Callable[[], float] = time.time,
    ) -> None:
        self._paths = paths
        self._clock = clock
        self._store = JsonStore(evolution_root(paths))

    # -- jobs -------------------------------------------------------------

    def create_job(self, *, agent_id: str, goal: str) -> CodeJob:
        root = self._require_root()
        job_id = new_ulid()
        work = evolution_root(self._paths) / "code" / job_id / "work"
        self._preflight(root)
        work.parent.mkdir(parents=True, exist_ok=True)
        try:
            shutil.copytree(root, work, ignore=self._ignore, symlinks=False)
        except (OSError, shutil.Error) as exc:
            raise HappyClawError(
                ErrorCode.EVOLUTION_CODE_DISABLED, f"复制仓库失败：{exc}"
            ) from exc
        now = _now(self._clock)
        job = CodeJob(
            id=job_id,
            agent_id=(agent_id or "").strip() or "main",
            goal=(goal or "").strip(),
            source_root=str(root),
            work_dir=str(work),
            status="running",
            stage="copied",
            created_at=now,
            updated_at=now,
        )
        self._save(job)
        self._prune()
        return job

    def list_jobs(self, *, limit: int = 20) -> list[CodeJob]:
        return [
            CodeJob.from_dict(item)
            for item in self._store.list_documents("code")[: max(int(limit), 1)]
        ]

    def get_job(self, job_id: str) -> CodeJob:
        payload = self._store.read(f"code/{job_id}/job.json")
        if not isinstance(payload, dict):
            raise HappyClawError(ErrorCode.EVOLUTION_JOB_NOT_FOUND, f"job {job_id} not found")
        return CodeJob.from_dict(payload)

    # -- files ------------------------------------------------------------

    def list_files(self, job_id: str, relative: str = "") -> list[dict[str, Any]]:
        job = self.get_job(job_id)
        work = Path(job.work_dir)
        directory = self._safe_path(work, relative)
        if not directory.is_dir():
            raise HappyClawError(ErrorCode.EVOLUTION_JOB_NOT_FOUND, f"{relative} 不是目录")
        entries: list[dict[str, Any]] = []
        for entry in sorted(directory.iterdir(), key=lambda item: (item.is_file(), item.name)):
            if entry.name in IGNORED_DIRS:
                continue
            entries.append(
                {
                    "name": entry.name,
                    "path": entry.relative_to(work).as_posix(),
                    "is_dir": entry.is_dir(),
                    "size": entry.stat().st_size if entry.is_file() else 0,
                }
            )
        return entries

    def read_file(self, job_id: str, relative: str) -> str:
        job = self.get_job(job_id)
        path = self._safe_path(Path(job.work_dir), relative)
        if not path.is_file():
            raise HappyClawError(ErrorCode.EVOLUTION_JOB_NOT_FOUND, f"{relative} 不存在")
        if path.stat().st_size > MAX_FILE_BYTES:
            raise HappyClawError(
                ErrorCode.EVOLUTION_TARGET_INVALID, f"文件超过 {MAX_FILE_BYTES // 1024} KiB"
            )
        blob = path.read_bytes()
        if not _is_text(blob):
            raise HappyClawError(ErrorCode.EVOLUTION_TARGET_INVALID, "不支持二进制文件")
        return blob.decode("utf-8", errors="replace")

    def write_file(self, job_id: str, relative: str, content: str) -> CodeJob:
        job = self.get_job(job_id)
        if job.status in {"approved", "discarded"}:
            raise HappyClawError(ErrorCode.EVOLUTION_GATE_FAILED, "任务已结束，不能再修改")
        path = self._safe_path(Path(job.work_dir), relative)
        if len(content.encode("utf-8")) > MAX_FILE_BYTES:
            raise HappyClawError(
                ErrorCode.EVOLUTION_TARGET_INVALID, f"文件超过 {MAX_FILE_BYTES // 1024} KiB"
            )
        path.parent.mkdir(parents=True, exist_ok=True)
        tmp = path.with_name(f".{path.name}.tmp")
        # write_bytes avoids CRLF translation so the copy matches the source.
        tmp.write_bytes(content.encode("utf-8"))
        os.replace(tmp, path)
        job.stage = "edited"
        job.updated_at = _now(self._clock)
        self._save(job)
        return job

    # -- checks -----------------------------------------------------------

    def run_checks(self, job_id: str, checks: list[str]) -> CodeJob:
        job = self.get_job(job_id)
        if job.status in {"approved", "discarded"}:
            raise HappyClawError(ErrorCode.EVOLUTION_GATE_FAILED, "任务已结束，不能再执行检查")
        wanted = [name for name in checks if name] or ["pytest"]
        unknown = [name for name in wanted if name not in CHECKS]
        if unknown:
            raise HappyClawError(
                ErrorCode.EVOLUTION_CHECK_UNSUPPORTED,
                f"不支持的检查：{', '.join(unknown)}",
                details={"supported": sorted(CHECKS)},
            )
        work = Path(job.work_dir)
        results: list[dict[str, Any]] = []
        for name in wanted:
            results.append(self._run_check(name, work))
        job.checks = results
        job.status = "checked"
        job.stage = "checked"
        job.updated_at = _now(self._clock)
        self._save(job)
        return job

    def _run_check(self, name: str, work: Path) -> dict[str, Any]:
        command = list(CHECKS[name])
        if command[0] == "npx":
            resolved = shutil.which("npx")
            if resolved is None:
                return {
                    "name": name,
                    "ok": False,
                    "exit_code": None,
                    "duration_ms": 0,
                    "output": "未找到 npx，请先安装 Node.js",
                }
            command[0] = resolved
        started = time.monotonic()
        try:
            completed = subprocess.run(  # noqa: S603 - fixed allowlist, shell=False
                command,
                cwd=str(work),
                capture_output=True,
                text=True,
                timeout=CHECK_TIMEOUT_S,
                check=False,
            )
        except subprocess.TimeoutExpired:
            return {
                "name": name,
                "ok": False,
                "exit_code": None,
                "duration_ms": int((time.monotonic() - started) * 1000),
                "output": f"超时（>{CHECK_TIMEOUT_S}s）",
            }
        except OSError as exc:
            return {
                "name": name,
                "ok": False,
                "exit_code": None,
                "duration_ms": int((time.monotonic() - started) * 1000),
                "output": f"无法执行：{exc}",
            }
        output = (completed.stdout or "") + (completed.stderr or "")
        return {
            "name": name,
            "ok": completed.returncode == 0,
            "exit_code": completed.returncode,
            "duration_ms": int((time.monotonic() - started) * 1000),
            "output": _clip(output, MAX_OUTPUT_BYTES),
        }

    # -- build ------------------------------------------------------------

    def build(self, job_id: str) -> CodeJob:
        """Build a wheel inside the copy; never installs or touches the source."""
        job = self.get_job(job_id)
        if job.status in {"approved", "discarded"}:
            raise HappyClawError(ErrorCode.EVOLUTION_GATE_FAILED, "任务已结束，不能再构建")
        work = Path(job.work_dir)
        dist = work / "dist"
        started = time.monotonic()
        attempts = (
            (
                "no-isolation",
                [
                    sys.executable,
                    "-m",
                    "build",
                    "--wheel",
                    "--no-isolation",
                    "--outdir",
                    str(dist),
                ],
            ),
            (
                "isolated",
                [sys.executable, "-m", "build", "--wheel", "--outdir", str(dist)],
            ),
        )
        last_error = ""
        for mode, command in attempts:
            try:
                completed = subprocess.run(  # noqa: S603 - fixed command, shell=False
                    command,
                    cwd=str(work),
                    capture_output=True,
                    text=True,
                    timeout=BUILD_TIMEOUT_S,
                    check=False,
                )
            except subprocess.TimeoutExpired:
                last_error = f"超时（>{BUILD_TIMEOUT_S}s）"
                break
            except OSError as exc:
                last_error = str(exc)
                break
            wheels = sorted(dist.glob("*.whl"))
            if completed.returncode == 0 and wheels:
                artifact = inspect_artifact(wheels[0])
                job.build = {
                    "ok": True,
                    "mode": mode,
                    "exit_code": 0,
                    "duration_ms": int((time.monotonic() - started) * 1000),
                    **artifact,
                }
                job.stage = "built"
                job.updated_at = _now(self._clock)
                self._save(job)
                return job
            last_error = _clip(
                (completed.stderr or completed.stdout or "").strip(), 4000
            )
        job.build = {
            "ok": False,
            "error": last_error or "构建失败",
            "duration_ms": int((time.monotonic() - started) * 1000),
        }
        job.stage = "build_failed"
        job.updated_at = _now(self._clock)
        self._save(job)
        return job

    # -- diff / approval --------------------------------------------------

    def diff(self, job_id: str) -> str:
        job = self.get_job(job_id)
        return self._build_diff(Path(job.source_root), Path(job.work_dir))

    def approve(self, job_id: str) -> CodeJob:
        job = self.get_job(job_id)
        if job.status == "discarded":
            raise HappyClawError(ErrorCode.EVOLUTION_GATE_FAILED, "任务已放弃")
        patch = self._build_diff(Path(job.source_root), Path(job.work_dir))
        job_dir = evolution_root(self._paths) / "code" / job.id
        (job_dir / "patch.diff").write_bytes(patch.encode("utf-8"))
        (job_dir / "evidence.md").write_bytes(self._evidence(job, patch).encode("utf-8"))
        job.diff = patch
        job.status = "approved"
        job.stage = "approved"
        job.approved_at = _now(self._clock)
        job.updated_at = job.approved_at
        self._save(job)
        return job

    def discard(self, job_id: str) -> CodeJob:
        job = self.get_job(job_id)
        job.status = "discarded"
        job.stage = "discarded"
        job.updated_at = _now(self._clock)
        self._save(job)
        return job

    def _evidence(self, job: CodeJob, patch: str) -> str:
        lines = [
            f"# 代码自迭代证据：{job.id}",
            "",
            f"- 目标：{job.goal or '（未填写）'}",
            f"- 源仓库：{job.source_root}",
            f"- 隔离副本：{job.work_dir}",
            f"- 生成时间：{time.strftime('%Y-%m-%d %H:%M:%S')}",
            "",
            "## 检查结果",
            "",
        ]
        if not job.checks:
            lines.append("（未执行检查）")
        for check in job.checks:
            state = "通过" if check.get("ok") else "失败"
            lines.append(
                f"- {check.get('name')}：{state}（exit={check.get('exit_code')}，"
                f"{check.get('duration_ms')}ms）"
            )
        lines.extend(["", "## 差异", "", "```diff", patch.strip() or "（无差异）", "```", ""])
        if job.build:
            lines.extend(["## 构建产物", ""])
            if job.build.get("ok"):
                lines.append(
                    f"- {job.build.get('name')}（{job.build.get('size')} B，"
                    f"sha256={job.build.get('sha256')}）"
                )
            else:
                lines.append(f"- 构建失败：{job.build.get('error')}")
            lines.append("")
        return "\n".join(lines)

    def _build_diff(self, source: Path, work: Path) -> str:
        chunks: list[str] = []
        total = 0
        for path in self._walk(work):
            relative = path.relative_to(work)
            original = source / relative
            try:
                new_blob = path.read_bytes()
            except OSError:
                continue
            if len(new_blob) > MAX_FILE_BYTES or not _is_text(new_blob):
                continue
            old_blob = b""
            if original.is_file():
                try:
                    old_blob = original.read_bytes()
                except OSError:
                    old_blob = b""
                if old_blob == new_blob:
                    continue
                if len(old_blob) > MAX_FILE_BYTES or not _is_text(old_blob):
                    continue
            diff = "".join(
                difflib.unified_diff(
                    old_blob.decode("utf-8", errors="replace").splitlines(keepends=True),
                    new_blob.decode("utf-8", errors="replace").splitlines(keepends=True),
                    fromfile=f"a/{relative.as_posix()}",
                    tofile=f"b/{relative.as_posix()}",
                )
            )
            if not diff:
                continue
            total += len(diff)
            if total > MAX_DIFF_BYTES:
                chunks.append(f"\n…（差异超过 {MAX_DIFF_BYTES // 1024} KiB，已截断）\n")
                break
            chunks.append(diff)
        return "".join(chunks)

    @staticmethod
    def _walk(root: Path) -> list[Path]:
        files: list[Path] = []
        for current, dirs, names in os.walk(root):
            dirs[:] = [name for name in dirs if name not in IGNORED_DIRS]
            for name in names:
                path = Path(current) / name
                if not path.is_symlink():
                    files.append(path)
        return files

    # -- internals --------------------------------------------------------

    def _require_root(self) -> Path:
        if not code_lab_enabled():
            raise HappyClawError(
                ErrorCode.EVOLUTION_CODE_DISABLED,
                "代码自迭代未开启（设置 HAPPYCLAW_EVOLUTION_CODE=1）",
            )
        root = code_lab_root()
        if root is None:
            raise HappyClawError(
                ErrorCode.EVOLUTION_CODE_DISABLED,
                "未配置可复制的仓库（设置 HAPPYCLAW_EVOLUTION_CODE_ROOT）",
            )
        if not root.is_dir():
            raise HappyClawError(
                ErrorCode.EVOLUTION_CODE_DISABLED, f"仓库目录不存在：{root}"
            )
        return root.resolve()

    def _preflight(self, root: Path) -> None:
        count = 0
        total = 0
        for current, dirs, names in os.walk(root):
            dirs[:] = [name for name in dirs if name not in IGNORED_DIRS]
            for name in names:
                path = Path(current) / name
                if path.is_symlink():
                    continue
                count += 1
                if count > MAX_FILES:
                    raise HappyClawError(
                        ErrorCode.EVOLUTION_CODE_DISABLED,
                        f"仓库文件数超过 {MAX_FILES}，请缩小范围",
                    )
                try:
                    total += path.stat().st_size
                except OSError:
                    continue
                if total > MAX_TOTAL_BYTES:
                    raise HappyClawError(
                        ErrorCode.EVOLUTION_CODE_DISABLED,
                        f"仓库体积超过 {MAX_TOTAL_BYTES // (1024 * 1024)} MB，请缩小范围",
                    )

    @staticmethod
    def _ignore(directory: str, names: list[str]) -> set[str]:
        """Skip heavy build directories and every symlink.

        Symlinks are dropped rather than followed so a link pointing outside the
        repository can never drag foreign content into the copy.
        """
        dropped: set[str] = set()
        for name in names:
            if name in IGNORED_DIRS or os.path.islink(os.path.join(directory, name)):
                dropped.add(name)
        return dropped

    @staticmethod
    def _safe_path(work: Path, relative: str) -> Path:
        raw = (relative or "").strip().replace("\\", "/")
        if raw.startswith("/") or ".." in raw.split("/"):
            raise HappyClawError(ErrorCode.EVOLUTION_TARGET_INVALID, f"非法路径：{relative!r}")
        root = work.resolve()
        candidate = (root / raw).resolve()
        if candidate != root and root not in candidate.parents:
            raise HappyClawError(ErrorCode.EVOLUTION_TARGET_INVALID, f"路径越界：{relative!r}")
        return candidate

    def _save(self, job: CodeJob) -> None:
        self._store.write(f"code/{job.id}/job.json", job.to_dict())

    def _prune(self) -> None:
        documents = self._store.list_documents("code")
        if len(documents) <= MAX_JOBS:
            return
        for item in documents[MAX_JOBS:]:
            job_id = str(item.get("id") or "")
            if not job_id:
                continue
            try:
                self._store.path(f"code/{job_id}/job.json").unlink()
            except OSError:
                continue


__all__ = ["CHECKS", "CodeLab", "IGNORED_DIRS"]
