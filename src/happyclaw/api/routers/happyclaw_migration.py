"""HappyClaw migration endpoints: scan local/Docker installs, preview, one-click migrate.

The scan is read-only.  Starting a migration creates a background job (files
are copied and the database is imported in a worker thread) whose progress is
polled through ``GET /api/migration/happyclaw/jobs/{job_id}``.
"""

from __future__ import annotations

import asyncio
import contextlib
import logging
import threading
import time
import uuid
from pathlib import Path
from typing import Any

from fastapi import APIRouter, Depends, Query
from pydantic import BaseModel

from happyclaw.api.deps import current_user, get_server
from happyclaw.infra.errors import ErrorCode, HappyClawError
from happyclaw.infra.migration import happyclaw_transfer as transfer
from happyclaw.infra.users.identity import User

logger = logging.getLogger(__name__)

router = APIRouter()

_JOBS: dict[str, dict[str, Any]] = {}
_TASKS: dict[str, asyncio.Task[None]] = {}
_ACTIVE_JOB: str | None = None
_LOCK = threading.RLock()
_MAX_JOBS = 20


class StartMigrationBody(BaseModel):
    source_id: str


def _copy_job(job: dict[str, Any]) -> dict[str, Any]:
    return {
        **job,
        "steps": [dict(step) for step in job.get("steps", [])],
        "result": dict(job["result"]) if isinstance(job.get("result"), dict) else job.get("result"),
    }


def _set_step(job: dict[str, Any], stage: str, status: str) -> None:
    steps: list[dict[str, Any]] = job["steps"]
    keys = [step["key"] for step in steps]
    if stage not in keys:
        return
    index = keys.index(stage)
    for i, step in enumerate(steps):
        if i < index and step["status"] != "failed":
            step["status"] = "done"
        elif i == index:
            step["status"] = status


def _apply_progress(job: dict[str, Any], stage: str, message: str, percent: int) -> None:
    with _LOCK:
        if stage != job.get("stage"):
            previous = job.get("stage")
            if previous and previous != stage:
                _set_step(job, previous, "done")
            _set_step(job, stage, "running")
        job["stage"] = stage
        job["message"] = message
        job["progress"] = max(0, min(100, int(percent)))
        if job["progress"] >= 100:
            _set_step(job, stage, "done")


async def _refresh_runtime(server: Any) -> None:
    """Point runtime singletons at the freshly imported control-plane rows."""
    from happyclaw.config import load_config  # noqa: PLC0415
    from happyclaw.infra.db.services import build_shared_services  # noqa: PLC0415

    services = server.services
    if services is None:
        return
    config = load_config(server.paths.config)
    new_services = build_shared_services(db=services.db, paths=server.paths, config=config)
    server.config = config
    server.services = new_services
    if server.app_runtime is not None:
        server.app_runtime.replace_services(new_services, config)
        with contextlib.suppress(Exception):
            await server.app_runtime.user_manager.boot()
    if server.plugin_manager is not None:
        with contextlib.suppress(Exception):
            server.plugin_manager.attach_control_plane(
                new_services.control_file_repo, new_services.settings_repo
            )
            server.plugin_manager.load_installed(install_deps=False)
    logger.info("runtime services refreshed after HappyClaw migration")


async def _run_job(job_id: str, source: transfer.HappyClawSource, server: Any) -> None:
    global _ACTIVE_JOB
    with _LOCK:
        job = _JOBS[job_id]
        job["status"] = "running"
        job["stage"] = "validate"
        _set_step(job, "validate", "running")
    try:
        if server.services is None:
            raise transfer.HappyClawMigrationError("server_not_ready", "control plane is not bound")
        result = await asyncio.to_thread(
            transfer.migrate_happyclaw_source,
            source,
            target_home=server.paths.root,
            target_db=server.services.db,
            target_db_path=server.paths.db,
            progress=lambda stage, message, percent: _apply_progress(
                job, stage, message, percent
            ),
        )
        await _refresh_runtime(server)
        result["restart_recommended"] = True
        with _LOCK:
            job["status"] = "succeeded"
            job["progress"] = 100
            job["stage"] = "verify"
            job["message"] = "migration complete"
            for step in job["steps"]:
                step["status"] = "done"
            job["result"] = result
            job["finished_at"] = int(time.time())
    except transfer.HappyClawMigrationError as exc:
        with _LOCK:
            job["status"] = "failed"
            job["error"] = {"code": exc.code, "message": exc.message}
            job["finished_at"] = int(time.time())
            current = job.get("stage")
            if current:
                _set_step(job, current, "failed")
    except Exception as exc:  # noqa: BLE001 - report unexpected failures to the job
        logger.exception("HappyClaw migration job %s failed", job_id)
        with _LOCK:
            job["status"] = "failed"
            job["error"] = {"code": "migration_failed", "message": str(exc)[:500]}
            job["finished_at"] = int(time.time())
            current = job.get("stage")
            if current:
                _set_step(job, current, "failed")
    finally:
        with _LOCK:
            if job_id == _ACTIVE_JOB:
                _ACTIVE_JOB = None
            transfer.write_job_record(server.paths.root, _copy_job(job))
        _TASKS.pop(job_id, None)


@router.get("/happyclaw/sources", summary="Scan for HappyClaw installs and containers")
async def list_happyclaw_sources(
    path: str | None = Query(None, description="Extra directory to inspect"),
    server: Any = Depends(get_server),
) -> dict[str, Any]:
    """Scan local HappyClaw data directories and Docker containers (read-only)."""
    extra = [Path(path).expanduser()] if path and path.strip() else None
    result = await asyncio.to_thread(
        transfer.scan_happyclaw_sources, target_home=server.paths.root, extra_paths=extra
    )
    return result


@router.get("/happyclaw/sources/{source_id}", summary="Preview one HappyClaw source")
async def get_happyclaw_source(
    source_id: str, server: Any = Depends(get_server)
) -> dict[str, Any]:
    """Detailed preview of one detected source and what migration would replace."""
    source = await asyncio.to_thread(
        transfer.resolve_happyclaw_source, source_id, target_home=server.paths.root
    )
    if source is None:
        raise HappyClawError(ErrorCode.NOT_FOUND, "HappyClaw source not found", status=404)
    return await asyncio.to_thread(
        transfer.build_source_detail, source, target_home=server.paths.root
    )


@router.post("/happyclaw/jobs", summary="Start one-click HappyClaw migration")
async def start_happyclaw_migration(
    body: StartMigrationBody,
    server: Any = Depends(get_server),
    user: User = Depends(current_user),
) -> dict[str, Any]:
    """Start a background migration of the chosen source into this HappyClaw."""
    _ = user
    global _ACTIVE_JOB
    with _LOCK:
        if _ACTIVE_JOB is not None and _ACTIVE_JOB in _JOBS:
            raise HappyClawError(
                ErrorCode.AGENT_BUSY,
                "a migration job is already running",
                status=409,
                details={"job_id": _ACTIVE_JOB},
            )
    source = await asyncio.to_thread(
        transfer.resolve_happyclaw_source, body.source_id, target_home=server.paths.root
    )
    if source is None:
        raise HappyClawError(ErrorCode.NOT_FOUND, "HappyClaw source not found", status=404)
    if source.is_target or (source.home and transfer._same_path(source.home, server.paths.root)):
        raise HappyClawError(
            ErrorCode.SLASH_BAD_ARGS, "cannot migrate a source into itself", status=400
        )
    if "postgres_source" in source.warnings:
        raise HappyClawError(
            ErrorCode.SINGLE_USER_UNSUPPORTED,
            "PostgreSQL-backed HappyClaw sources are not supported",
            status=400,
        )
    job_id = uuid.uuid4().hex[:16]
    job: dict[str, Any] = {
        "job_id": job_id,
        "source_id": source.id,
        "source_label": source.label,
        "source_kind": source.kind,
        "status": "queued",
        "stage": "validate",
        "message": "",
        "progress": 0,
        "steps": [{"key": key, "status": "pending"} for key in transfer.PROGRESS_STAGES],
        "started_at": int(time.time()),
        "finished_at": None,
        "error": None,
        "result": None,
    }
    with _LOCK:
        _JOBS[job_id] = job
        _ACTIVE_JOB = job_id
        # Keep the in-memory history bounded.
        while len(_JOBS) > _MAX_JOBS:
            oldest = next(
                (key for key, item in _JOBS.items() if item.get("status") not in ("queued", "running")),
                None,
            )
            if oldest is None:
                break
            _JOBS.pop(oldest, None)
        snapshot = _copy_job(job)
    task = asyncio.create_task(_run_job(job_id, source, server))
    _TASKS[job_id] = task
    return snapshot


@router.get("/happyclaw/jobs", summary="List recent HappyClaw migration jobs")
async def list_happyclaw_jobs() -> list[dict[str, Any]]:
    with _LOCK:
        jobs = [_copy_job(job) for job in _JOBS.values()]
    jobs.sort(key=lambda item: item.get("started_at") or 0, reverse=True)
    return jobs


@router.get("/happyclaw/jobs/{job_id}", summary="Poll HappyClaw migration job progress")
async def get_happyclaw_job(job_id: str) -> dict[str, Any]:
    with _LOCK:
        job = _JOBS.get(job_id)
        if job is None:
            raise HappyClawError(ErrorCode.NOT_FOUND, "migration job not found", status=404)
        return _copy_job(job)
