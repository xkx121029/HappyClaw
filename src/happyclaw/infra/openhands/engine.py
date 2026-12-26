"""Backend-facing OpenHands engine.

Wraps the OpenHands SDK invocation inside an isolated interpreter subprocess so
HappyClaw's server startup and its own Python environment remain unaffected.
The runtime location is configurable (env ``HAPPYCLAW_OPENHANDS_PYTHON`` or the
``tools/agentic/bootstrap.py`` default ``.tools/openhands-venv``).
"""

from __future__ import annotations

import json
import os
import shutil
import subprocess
from collections.abc import Callable
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

RUNNER = Path(__file__).with_name("runner.py")
REPO_ROOT = Path(__file__).resolve().parents[3]
DEFAULT_VENV = REPO_ROOT / ".tools" / "openhands-venv"


class OpenHandsError(RuntimeError):
    """Raised when the OpenHands engine cannot fulfill a request."""


@dataclass
class OpenHandsStatus:
    available: bool
    runtime: str | None = None
    hint: str = ""
    details: dict[str, Any] = field(default_factory=dict)

    def as_dict(self) -> dict[str, Any]:
        return {
            "available": self.available,
            "runtime": self.runtime,
            "hint": self.hint,
            "details": self.details,
        }


@dataclass
class OpenHandsRunResult:
    ok: bool
    task: str
    detail: str = ""
    error: str = ""
    raw: dict[str, Any] = field(default_factory=dict)

    def as_dict(self) -> dict[str, Any]:
        return {
            "ok": self.ok,
            "task": self.task,
            "detail": self.detail,
            "error": self.error,
            "raw": self.raw,
        }


def _default_python() -> Path | None:
    override = os.environ.get("HAPPYCLAW_OPENHANDS_PYTHON")
    if override:
        return Path(override)
    for candidate in (
        DEFAULT_VENV / "Scripts" / "python.exe",
        DEFAULT_VENV / "bin" / "python",
    ):
        if candidate.is_file():
            return candidate
    return None


class OpenHandsEngine:
    """Lazy-resolving backend adapter for the OpenHands coding agent."""

    def __init__(
        self,
        *,
        python: str | Path | None = None,
        runner: Path | None = None,
        executor: Callable[..., subprocess.CompletedProcess[str]] | None = None,
        timeout: int = 900,
    ) -> None:
        self._python = python
        self._runner = runner or RUNNER
        self._executor = executor
        self._timeout = timeout

    def resolve_python(self) -> Path | None:
        candidate = Path(self._python) if self._python else _default_python()
        if candidate is None:
            return None
        found = shutil.which(str(candidate)) or (str(candidate) if candidate.is_file() else None)
        return Path(found) if found else None

    def status(self) -> OpenHandsStatus:
        python = self.resolve_python()
        if python is None:
            return OpenHandsStatus(
                available=False,
                hint=(
                    "OpenHands SDK runtime not installed. Run "
                    "`python tools/agentic/bootstrap.py install-openhands` "
                    "(or set HAPPYCLAW_OPENHANDS_PYTHON). On Windows use WSL."
                ),
                details={"runner": str(self._runner)},
            )
        # Probe the isolated interpreter for a working SDK import without
        # loading it into the HappyClaw process.
        probe = "import openhands.sdk"
        try:
            proc = self._execute([str(python), "-c", probe], timeout=60)
            ok = proc.returncode == 0
            err = proc.stderr.strip() if not ok else ""
        except (OSError, subprocess.TimeoutExpired) as exc:
            ok, err = False, str(exc)
        return OpenHandsStatus(
            available=ok,
            runtime=str(python),
            hint="" if ok else (
                f"OpenHands SDK present but not importable in {python}: {err}. "
                "On native Windows this is typically pywin32/WSL; see "
                "docs/agentic-workflow.md."
            ),
            details={"runner": str(self._runner), "probe_error": err},
        )

    def run(
        self,
        task: str,
        *,
        workspace: str | Path,
        model: str | None = None,
        api_key: str | None = None,
        base_url: str | None = None,
        accept_gate: bool = True,
    ) -> OpenHandsRunResult:
        if not task or not str(task).strip():
            raise OpenHandsError("task must be a non-empty string")
        ws = Path(workspace).resolve()
        if not ws.is_dir():
            raise OpenHandsError(f"workspace does not exist: {ws}")

        state = self.status()
        if not state.available:
            raise OpenHandsError(state.hint or "OpenHands runtime unavailable")

        prompt = str(task).strip()
        if accept_gate:
            prompt = (
                prompt
                + "\n\nAcceptance: before finishing, run "
                + "`python tools/agentic/agent_gate.py quick` "
                + "and fix any failures."
            )
        job = {
            "task": prompt,
            "workspace": str(ws),
            "model": model,
            "api_key": api_key or os.environ.get("LLM_API_KEY"),
            "base_url": base_url or os.environ.get("LLM_BASE_URL"),
        }
        python = self.resolve_python()
        assert python is not None
        try:
            proc = self._execute(
                [str(python), str(self._runner)],
                input=json.dumps(job, ensure_ascii=False),
                timeout=self._timeout,
            )
        except subprocess.TimeoutExpired as exc:
            raise OpenHandsError(f"OpenHands run timed out after {self._timeout}s") from exc
        except OSError as exc:
            raise OpenHandsError(f"Failed to launch OpenHands runner: {exc}") from exc

        stdout = proc.stdout.strip()
        try:
            payload = json.loads(stdout.splitlines()[-1]) if stdout else {}
        except json.JSONDecodeError as exc:
            raise OpenHandsError(
                f"Invalid runner output: {stdout[:500] or proc.stderr[:500]}"
            ) from exc
        return OpenHandsRunResult(
            ok=bool(payload.get("ok")),
            task=str(task),
            detail=str(payload.get("detail", "")),
            error=str(payload.get("error", "")),
            raw=payload,
        )

    def _execute(
        self,
        args: list[str],
        *,
        input: str | None = None,
        timeout: int | None = None,
    ) -> subprocess.CompletedProcess[str]:
        if self._executor is not None:
            return self._executor(args, input=input, timeout=timeout or self._timeout)
        return subprocess.run(
            args,
            input=input,
            capture_output=True,
            text=True,
            errors="replace",
            check=False,
            timeout=timeout,
        )
