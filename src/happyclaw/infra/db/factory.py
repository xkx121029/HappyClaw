"""Open a database pool from process configuration."""

from __future__ import annotations

import sqlite3
from pathlib import Path

from happyclaw.config import HappyClawConfig, database_env_configured
from happyclaw.infra.db.pool import DatabasePool, PostgresPool, SqlitePool
from happyclaw.infra.errors import corrupt_database_error, database_open_failed_error
from happyclaw.infra.utils.paths import PathLayout

# SQLite reports both "this file is not a database" and "permission denied /
# locked / disk full" as ``DatabaseError``; only the former justifies telling the
# owner to move the file aside and rebuild.
_CORRUPT_DB_MARKERS = (
    "file is not a database",
    "file is encrypted or is not a database",
    "database disk image is malformed",
    "malformed database schema",
)


def _looks_corrupt(detail: str) -> bool:
    lowered = detail.lower()
    return any(marker in lowered for marker in _CORRUPT_DB_MARKERS)


def resolve_sqlite_db_path(config: HappyClawConfig, paths: PathLayout) -> Path:
    """Return the SQLite file path that ``open_database`` would use for sqlite."""
    db_cfg = config.database
    if config.database_in_file or database_env_configured():
        return db_cfg.resolve_sqlite_path(paths.root)
    return paths.db


def should_defer_control_plane_db(config: HappyClawConfig, paths: PathLayout) -> bool:  # noqa: ARG001
    """Deprecated: single-user mode always opens the default SQLite control plane.

    Kept as a public name for older callers/tests. Deferring the DB made a clean
    ``HAPPYCLAW_HOME`` wait for the setup wizard, which left ``/api/health``
    unreachable for up to 90s on first launch.
    """
    return False


def open_database(config: HappyClawConfig, paths: PathLayout) -> DatabasePool:
    """Return a DB pool for the configured driver.

    When ``config.json`` has no ``database`` section and no ``HAPPYCLAW_DATABASE_*``
    env overrides are set, falls back to ``paths.db`` (legacy layout).
    """
    db_cfg = config.database
    if db_cfg.is_postgresql:
        return PostgresPool(db_cfg.postgresql_conninfo())

    db_path = resolve_sqlite_db_path(config, paths)
    try:
        return SqlitePool(db_path)
    except sqlite3.DatabaseError as exc:
        # A damaged/foreign file would otherwise surface as a raw traceback and
        # the process would exit without telling the owner how to recover. Other
        # open failures (permissions, locks, disk full) must not be reported as
        # corruption — the recovery advice differs.
        detail = str(exc)
        if _looks_corrupt(detail):
            raise corrupt_database_error(db_path, detail) from exc
        raise database_open_failed_error(db_path, detail) from exc
