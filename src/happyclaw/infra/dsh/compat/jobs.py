"""Persistent job scheduler for DSH ``jobs`` services.

A DSH bundle registers a job once; the definition is persisted to the plugin's
data dir so it survives a host restart, and a daemon thread in this process
invokes the bundle's handler through the Node runner (``jobs.run``).

Only the interval forms HappyClaw can honour are accepted: ``everyMs`` /
``intervalMs`` / ``seconds`` and the common ``*/N * * * *`` minute cron. Anything
else is refused with ``HOST_JOBS_CRON_UNSUPPORTED`` instead of being silently
approximated.
"""

from __future__ import annotations

import json
import logging
import re
import threading
import time
from collections.abc import Callable, Mapping
from pathlib import Path
from typing import Any

logger = logging.getLogger(__name__)

MIN_EVERY_MS = 60_000
MAX_JOBS = 16
FAILURE_LIMIT = 5
TICK_SECONDS = 5.0

_CRON_STEP = re.compile(r"^\*/(\d{1,2})\s+\*\s+\*\s+\*\s+\*$")


def cron_to_every_ms(expr: str) -> int | None:
    """Translate ``*/N * * * *`` (N dividing 60) into milliseconds."""

    match = _CRON_STEP.match(expr.strip())
    if not match:
        return None
    step = int(match.group(1))
    if step <= 0 or step > 60 or 60 % step:
        return None
    return step * 60_000


class JobScheduler:
    """Own the job table of exactly one plugin."""

    def __init__(
        self,
        plugin_id: str,
        *,
        data_dir: Path,
        run_job: Callable[[str], bool],
    ) -> None:
        self.plugin_id = plugin_id
        self._run_job = run_job
        self._path = Path(data_dir) / "jobs.json"
        self._lock = threading.RLock()
        self._jobs: dict[str, dict[str, Any]] = {}
        self._thread: threading.Thread | None = None
        self._stop = threading.Event()
        self._load()

    # -- persistence -------------------------------------------------------
    def _load(self) -> None:
        try:
            raw = json.loads(self._path.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError):
            return
        if not isinstance(raw, dict):
            return
        now = time.time() * 1000
        for name, item in raw.items():
            if not isinstance(item, dict):
                continue
            every = int(item.get("everyMs") or 0)
            if every < MIN_EVERY_MS:
                continue
            self._jobs[str(name)] = {
                "name": str(name),
                "everyMs": every,
                "cron": str(item.get("cron") or ""),
                "description": str(item.get("description") or ""),
                "runs": int(item.get("runs") or 0),
                "failures": 0,
                "nextRunAt": now + every,
                "disabled": bool(item.get("disabled")),
                "reasonCode": str(item.get("reasonCode") or ""),
            }

    def _save_locked(self) -> None:
        payload = {
            name: {
                "everyMs": job["everyMs"],
                "cron": job.get("cron", ""),
                "description": job.get("description", ""),
                "runs": job.get("runs", 0),
                "disabled": bool(job.get("disabled")),
                "reasonCode": job.get("reasonCode", ""),
            }
            for name, job in self._jobs.items()
        }
        try:
            self._path.parent.mkdir(parents=True, exist_ok=True)
            temp = self._path.with_suffix(".json.tmp")
            temp.write_text(json.dumps(payload, ensure_ascii=False, indent=2), encoding="utf-8")
            temp.replace(self._path)
        except OSError:
            logger.debug("dsh jobs: could not persist %s", self._path, exc_info=True)

    # -- lifecycle ---------------------------------------------------------
    def start(self) -> None:
        """Resume persisted jobs and start the ticker if any job exists."""

        with self._lock:
            if not self._jobs:
                return
            if self._thread is not None and self._thread.is_alive():
                return
            self._stop.clear()
            self._thread = threading.Thread(
                target=self._loop,
                name=f"dsh-jobs-{self.plugin_id}",
                daemon=True,
            )
            self._thread.start()

    def stop(self) -> None:
        self._stop.set()
        thread = self._thread
        self._thread = None
        if thread is not None and thread.is_alive():
            thread.join(timeout=2.0)

    def _loop(self) -> None:
        while not self._stop.wait(TICK_SECONDS):
            self._tick_once()

    # -- job table ---------------------------------------------------------
    def handle(self, method: str, params: Mapping[str, Any] | None) -> dict[str, Any] | None:
        if method == "jobs.register" or method == "jobs.schedule" or method == "jobs.add":
            return self.register(params or {})
        if method == "jobs.list":
            return {"ok": True, "jobs": self.snapshot()}
        if method == "jobs.remove":
            name = str((params or {}).get("name") or "")
            return self.remove(name)
        if method == "jobs.runNow":
            name = str((params or {}).get("name") or "")
            return self.run_now(name)
        return None

    def register(self, params: Mapping[str, Any]) -> dict[str, Any]:
        name = str(params.get("name") or params.get("id") or "").strip()
        if not name:
            return {"ok": False, "code": "HOST_JOBS_INVALID", "reason": "job name is required"}
        every_ms = int(params.get("everyMs") or params.get("intervalMs") or 0)
        if not every_ms and params.get("seconds"):
            every_ms = int(float(params.get("seconds")) * 1000)
        cron = str(params.get("cron") or "").strip()
        if not every_ms and cron:
            parsed = cron_to_every_ms(cron)
            if parsed is None:
                return {
                    "ok": False,
                    "code": "HOST_JOBS_CRON_UNSUPPORTED",
                    "reason": "only */N * * * * with N dividing 60 is supported",
                }
            every_ms = parsed
        if not every_ms:
            return {"ok": False, "code": "HOST_JOBS_INVALID", "reason": "everyMs or cron is required"}
        if every_ms < MIN_EVERY_MS:
            return {
                "ok": False,
                "code": "HOST_JOBS_INTERVAL_TOO_SMALL",
                "reason": f"minimum interval is {MIN_EVERY_MS}ms",
            }
        with self._lock:
            if name not in self._jobs and len(self._jobs) >= MAX_JOBS:
                return {"ok": False, "code": "HOST_JOBS_LIMIT", "reason": f"at most {MAX_JOBS} jobs"}
            job = self._jobs.get(name) or {}
            job.update(
                {
                    "name": name,
                    "everyMs": every_ms,
                    "cron": cron,
                    "description": str(params.get("description") or ""),
                    "runs": int(job.get("runs") or 0),
                    "failures": 0,
                    "nextRunAt": time.time() * 1000 + every_ms,
                    "disabled": False,
                    "reasonCode": "",
                }
            )
            self._jobs[name] = job
            self._save_locked()
        self.start()
        return {"ok": True, "name": name, "everyMs": every_ms}

    def remove(self, name: str) -> dict[str, Any]:
        with self._lock:
            existed = self._jobs.pop(name, None) is not None
            self._save_locked()
        return {"ok": existed, "name": name}

    def run_now(self, name: str) -> dict[str, Any]:
        ok = self._invoke(name)
        return {"ok": ok, "name": name}

    # -- execution ---------------------------------------------------------
    def _invoke(self, name: str) -> bool:
        try:
            return bool(self._run_job(name))
        except Exception:  # pragma: no cover - runner failures are normal
            logger.debug("dsh job %s/%s raised", self.plugin_id, name, exc_info=True)
            return False

    def _tick_once(self) -> None:
        now = time.time() * 1000
        due: list[str] = []
        with self._lock:
            for job in self._jobs.values():
                if job.get("disabled"):
                    continue
                if now >= float(job.get("nextRunAt") or 0):
                    job["nextRunAt"] = now + int(job["everyMs"])
                    due.append(str(job["name"]))
        for name in due:
            ok = self._invoke(name)
            with self._lock:
                job = self._jobs.get(name)
                if job is None:
                    continue
                if ok:
                    job["runs"] = int(job.get("runs") or 0) + 1
                    job["failures"] = 0
                else:
                    job["failures"] = int(job.get("failures") or 0) + 1
                    if job["failures"] >= FAILURE_LIMIT:
                        job["disabled"] = True
                        job["reasonCode"] = "HOST_JOB_DISABLED_AFTER_FAILURES"
                self._save_locked()

    def snapshot(self) -> dict[str, dict[str, Any]]:
        with self._lock:
            return {
                name: {
                    "everyMs": job["everyMs"],
                    "cron": job.get("cron", ""),
                    "description": job.get("description", ""),
                    "runs": int(job.get("runs") or 0),
                    "failures": int(job.get("failures") or 0),
                    "nextRunAt": job.get("nextRunAt"),
                    "disabled": bool(job.get("disabled")),
                    "reasonCode": job.get("reasonCode", ""),
                }
                for name, job in self._jobs.items()
            }


__all__ = ["JobScheduler", "MIN_EVERY_MS", "MAX_JOBS", "cron_to_every_ms"]
