"""Job scheduler: interval validation, cron mapping and failure cut-off."""

from __future__ import annotations

import json
from pathlib import Path

from happyclaw.infra.dsh.compat.jobs import (
    FAILURE_LIMIT,
    JobScheduler,
    MIN_EVERY_MS,
    cron_to_every_ms,
)


def _scheduler(tmp_path: Path, runs: list[str], ok: bool = True) -> JobScheduler:
    def run_job(name: str) -> bool:
        runs.append(name)
        return ok

    return JobScheduler("dsh:demo", data_dir=tmp_path, run_job=run_job)


def test_cron_to_every_ms():
    assert cron_to_every_ms("*/5 * * * *") == 5 * 60_000
    assert cron_to_every_ms("*/7 * * * *") is None
    assert cron_to_every_ms("0 * * * *") is None
    assert cron_to_every_ms("garbage") is None


def test_register_requires_interval(tmp_path):
    scheduler = _scheduler(tmp_path, [])
    assert scheduler.register({})["code"] == "HOST_JOBS_INVALID"
    assert scheduler.register({"name": "x"})["code"] == "HOST_JOBS_INVALID"
    assert scheduler.register({"name": "x", "everyMs": 1000})["code"] == "HOST_JOBS_INTERVAL_TOO_SMALL"
    assert scheduler.register({"name": "x", "cron": "*/7 * * * *"})["code"] == "HOST_JOBS_CRON_UNSUPPORTED"


def test_register_persists_and_tick_runs(tmp_path):
    runs: list[str] = []
    scheduler = _scheduler(tmp_path, runs)
    assert scheduler.register({"name": "tick", "everyMs": MIN_EVERY_MS})["ok"] is True
    stored = json.loads((tmp_path / "jobs.json").read_text(encoding="utf-8"))
    assert stored["tick"]["everyMs"] == MIN_EVERY_MS

    # Force the job due, then tick once without waiting for the thread.
    with scheduler._lock:  # noqa: SLF001 - deterministic unit test
        scheduler._jobs["tick"]["nextRunAt"] = 0
    scheduler._tick_once()
    assert runs == ["tick"]
    assert scheduler.snapshot()["tick"]["runs"] == 1


def test_failures_disable_job(tmp_path):
    runs: list[str] = []
    scheduler = _scheduler(tmp_path, runs, ok=False)
    scheduler.register({"name": "tick", "everyMs": MIN_EVERY_MS})
    for _ in range(FAILURE_LIMIT):
        with scheduler._lock:  # noqa: SLF001
            scheduler._jobs["tick"]["nextRunAt"] = 0
        scheduler._tick_once()
    snapshot = scheduler.snapshot()["tick"]
    assert snapshot["disabled"] is True
    assert snapshot["reasonCode"] == "HOST_JOB_DISABLED_AFTER_FAILURES"


def test_reload_restores_jobs(tmp_path):
    scheduler = _scheduler(tmp_path, [])
    scheduler.register({"name": "tick", "cron": "*/2 * * * *"})
    scheduler.stop()

    restored = _scheduler(tmp_path, [])
    assert restored.snapshot()["tick"]["everyMs"] == 2 * 60_000


def test_job_limit(tmp_path):
    scheduler = _scheduler(tmp_path, [])
    for index in range(16):
        assert scheduler.register({"name": f"job{index}", "everyMs": MIN_EVERY_MS})["ok"] is True
    overflow = scheduler.register({"name": "extra", "everyMs": MIN_EVERY_MS})
    assert overflow["code"] == "HOST_JOBS_LIMIT"
