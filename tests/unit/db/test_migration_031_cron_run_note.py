"""Migration 031: ``cron_runs.note`` lands and the watermark advances exactly once."""

from __future__ import annotations

from pathlib import Path

from happyclaw.infra.db.migrate import run_migrations
from happyclaw.infra.db.pool import SqlitePool


def _version(db: SqlitePool) -> int:
    with db.connect() as conn:
        return int(conn.execute("SELECT version FROM _schema_version").fetchone()["version"])


def _columns(db: SqlitePool, table: str) -> set[str]:
    with db.connect() as conn:
        return {str(row["name"]) for row in conn.execute(f"PRAGMA table_info({table})")}


def test_031_is_idempotent_when_the_column_landed_before_the_watermark(
    tmp_path: Path,
) -> None:
    db = SqlitePool(tmp_path / "upgrade.db")
    run_migrations(db)
    assert "note" in _columns(db, "cron_runs")
    assert _version(db) == 31

    # Crash window: the column exists but the version row still says 30.
    with db.connect() as conn:
        conn.execute("UPDATE _schema_version SET version = 30")

    run_migrations(db)

    assert "note" in _columns(db, "cron_runs")
    assert _version(db) == 31


def test_031_survives_restore_without_cron_tables(tmp_path: Path) -> None:
    """Restore from an older physical schema with no cron tables at all.

    v30 skips ``cron_runs`` entirely when ``cron_jobs`` is absent, so v31 must
    not fail the whole upgrade chain on a table that was never created.
    """
    db = SqlitePool(tmp_path / "upgrade.db")
    run_migrations(db)
    with db.connect() as conn:
        conn.execute("DROP TABLE cron_runs")
        conn.execute("DROP TABLE cron_jobs")
        conn.execute("UPDATE _schema_version SET version = 30")

    run_migrations(db)

    assert _version(db) == 31
    # ``cron_jobs`` is still absent, so the ledger must not silently reappear
    # half-built; the always-repair pass keeps both tables absent.
    assert _columns(db, "cron_jobs") == set()
    assert _columns(db, "cron_runs") == set()


def test_031_recreates_ledger_with_note_when_cron_jobs_survive(
    tmp_path: Path,
) -> None:
    """Restore path where ``cron_jobs`` survives but ``cron_runs`` does not.

    The v31 guard skips the missing table, then the always-repair pass
    recreates ``cron_runs`` complete with the ``note`` column.
    """
    db = SqlitePool(tmp_path / "upgrade.db")
    run_migrations(db)
    with db.connect() as conn:
        conn.execute("DROP TABLE cron_runs")
        conn.execute("UPDATE _schema_version SET version = 30")

    run_migrations(db)

    assert _version(db) == 31
    assert "note" in _columns(db, "cron_runs")
