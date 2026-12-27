"""Discover HappyClaw installations on this machine and migrate them into HappyClaw.

A source is either a local HappyClaw data directory (``~/.happyclaw`` and friends) or a
Docker container running HappyClaw (bind mount, named volume, or read through
``docker cp``).  Both are the same on-disk shape: a SQLite control-plane DB,
``config.json`` and asset directories (agents, knowledge, plugins, ...).

Migration is a full-state replacement: the target gets the source database
(migrated to the current schema, paths rewritten to the target home) and the
source asset directories, after backing up the current target state.  The
database import happens in a single transaction through ``ATTACH`` so a failed
run leaves the live control plane untouched.
"""

from __future__ import annotations

import contextlib
import hashlib
import json
import logging
import os
import re
import shutil
import sqlite3
import subprocess
import tempfile
import time
from collections.abc import Callable
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

logger = logging.getLogger(__name__)

# ---------------------------------------------------------------------------
# Layout conventions
# ---------------------------------------------------------------------------

HAPPYCLAW_DIR_NAME = ".happyclaw"
HAPPYCLAW_DIR_NAME = ".happyclaw"
DB_FILE_NAMES = ("happyclaw.db", "happyclaw.db")

# Top-level directories under an HappyClaw home that hold user state worth moving.
# Caches, logs, downloaded models and machine-local TLS/signing material stay
# behind; they are rebuilt on demand or are not portable.
MIGRATED_DIRS = (
    "agents",
    "knowledge",
    "skill-packages",
    "published_experts",
    "plugins",
    "market",
    "projects",
    "sessions",
    "avatars",
    "security",
    "connector",
    "connector-cli",
    "device-link",
)
MIGRATED_FILES = ("env",)

# Names never copied out of a migrated tree.
COPY_SKIP_DIRS = frozenset(
    {
        "node_modules",
        "__pycache__",
        ".git",
        ".venv",
        ".mypy_cache",
        ".pytest_cache",
        ".ruff_cache",
        "logs",
        "backups",
    }
)

# Tables/columns that may embed the source home path and must be rewritten to
# the target home.  Message bodies and trajectories are intentionally left
# alone: they are historical content, not live configuration.
PATH_COLUMNS: tuple[tuple[str, str], ...] = (
    ("agents", "config_json"),
    ("threads", "workspace_dir"),
    ("threads", "artifacts"),
    ("projects", "root_dir"),
)

STATS_TABLES = (
    "agents",
    "threads",
    "thread_messages",
    "providers",
    "users",
    "knowledge_bases",
    "skill_packages",
    "published_experts",
    "cron_jobs",
    "channels",
    "connectors",
    "projects",
    "sessions",
)

BACKUP_ROOT_NAME = "migration-backups"
JOBS_DIR_NAME = "migration-jobs"
PROGRESS_STAGES = ("validate", "snapshot", "backup", "files", "database", "verify")

_DOCKER_PS_FORMAT = "{{json .}}"
_DOCKER_TIMEOUT = 10
_DOCKER_COPY_TIMEOUT = 300
_DOCKER_PROBE_FILES = (
    "happyclaw.db",
    "happyclaw.db-wal",
    "happyclaw.db-shm",
    "happyclaw.db",
    "happyclaw.db-wal",
    "happyclaw.db-shm",
    "config.json",
    "version",
    "VERSION",
)

ProgressFn = Callable[[str, str, int], None]


class HappyClawMigrationError(RuntimeError):
    """A migration step failed; ``code`` is stable for API/i18n wording."""

    def __init__(self, code: str, message: str) -> None:
        super().__init__(message)
        self.code = code
        self.message = message


# ---------------------------------------------------------------------------
# Small helpers
# ---------------------------------------------------------------------------


def _norm(path: str | Path) -> str:
    return os.path.normcase(os.path.abspath(os.path.expanduser(str(path))))


def _same_path(a: str | Path, b: str | Path) -> bool:
    return _norm(a) == _norm(b)


def _display_path(path: Path) -> str:
    try:
        rel = path.resolve().relative_to(Path.home().resolve())
        return f"~/{rel.as_posix()}" if rel.parts else "~"
    except (OSError, ValueError):
        return str(path)


def _source_id(kind: str, anchor: str) -> str:
    digest = hashlib.sha1(f"{kind}|{anchor}".encode()).hexdigest()[:12]
    return f"{kind}-{digest}"


def _safe_json_load(path: Path) -> dict[str, Any]:
    try:
        data = json.loads(path.read_text(encoding="utf-8-sig"))
    except (OSError, ValueError):
        return {}
    return data if isinstance(data, dict) else {}


# ---------------------------------------------------------------------------
# SQLite reading
# ---------------------------------------------------------------------------


def _copy_sqlite(src: Path, dest: Path) -> None:
    """Consistent snapshot of ``src`` into ``dest`` (WAL-safe, live DB safe)."""
    dest.parent.mkdir(parents=True, exist_ok=True)
    if dest.exists():
        dest.unlink()
    source = _open_ro(src)
    try:
        target = sqlite3.connect(str(dest))
        try:
            with target:
                source.backup(target)
        finally:
            target.close()
    finally:
        source.close()


def _open_ro(db_path: Path, workdir: Path | None = None) -> sqlite3.Connection:
    """Open ``db_path`` read-only; fall back to a temp snapshot when locked."""
    uri = f"{db_path.resolve().as_uri()}?mode=ro"
    try:
        conn = sqlite3.connect(uri, uri=True, timeout=3)
        conn.row_factory = sqlite3.Row
        conn.execute("SELECT 1 FROM sqlite_master LIMIT 1").fetchone()
        return conn
    except sqlite3.Error:
        if workdir is None:
            raise
        snap_dir = Path(tempfile.mkdtemp(prefix="happyclaw-snap-", dir=str(workdir)))
        snap = snap_dir / db_path.name
        shutil.copy2(db_path, snap)
        for suffix in ("-wal", "-shm"):
            sidecar = Path(str(db_path) + suffix)
            if sidecar.exists():
                with contextlib.suppress(OSError):
                    shutil.copy2(sidecar, Path(str(snap) + suffix))
        conn = sqlite3.connect(str(snap))
        conn.row_factory = sqlite3.Row
        return conn


def _table_names(conn: sqlite3.Connection) -> set[str]:
    try:
        rows = conn.execute("SELECT name FROM sqlite_master WHERE type='table'").fetchall()
    except sqlite3.Error:
        return set()
    return {str(row[0]) for row in rows}


def _count(conn: sqlite3.Connection, tables: set[str], table: str) -> int:
    if table not in tables:
        return 0
    try:
        row = conn.execute(f'SELECT COUNT(*) FROM "{table}"').fetchone()
    except sqlite3.Error:
        return 0
    return int(row[0]) if row else 0


def _read_config_db(home: Path) -> tuple[Path | None, str | None]:
    """Return ``(sqlite path, warning)`` from ``home/config.json``."""
    cfg = _safe_json_load(home / "config.json")
    database = cfg.get("database")
    if not isinstance(database, dict):
        return None, None
    driver = str(database.get("driver") or "sqlite").lower()
    if driver != "sqlite":
        return None, "postgres_source"
    raw = str(database.get("sqlite_path") or "").strip()
    if not raw:
        return None, None
    candidate = Path(raw).expanduser()
    if not candidate.is_absolute():
        candidate = home / candidate
    return candidate, None


def resolve_db_file(home: Path) -> Path | None:
    """Locate the SQLite control-plane DB inside an HappyClaw home."""
    configured, _ = _read_config_db(home)
    candidates: list[Path] = []
    if configured is not None:
        candidates.append(configured)
    candidates.extend(home / name for name in DB_FILE_NAMES)
    for path in candidates:
        if path.is_file():
            return path
    return None


def _read_db_metadata(db_path: Path, workdir: Path | None = None) -> dict[str, Any]:
    """Stats, agents and providers from an HappyClaw/HappyClaw SQLite DB."""
    out: dict[str, Any] = {
        "stats": dict.fromkeys(STATS_TABLES, 0),
        "agents": [],
        "providers": [],
        "schema_version": None,
        "warnings": [],
        "ok": False,
    }
    try:
        conn = _open_ro(db_path, workdir)
    except (sqlite3.Error, OSError) as exc:
        out["warnings"].append("db_unreadable")
        logger.info("cannot read HappyClaw database %s: %s", db_path, exc)
        return out
    try:
        tables = _table_names(conn)
        out["ok"] = bool(tables)
        out["stats"] = {name: _count(conn, tables, name) for name in STATS_TABLES}
        if "_schema_version" in tables:
            with contextlib.suppress(sqlite3.Error):
                row = conn.execute("SELECT MAX(version) FROM _schema_version").fetchone()
                if row and row[0] is not None:
                    out["schema_version"] = int(row[0])
        if "agents" in tables:
            with contextlib.suppress(sqlite3.Error):
                rows = conn.execute(
                    "SELECT agent_id, name FROM agents ORDER BY id LIMIT 200"
                ).fetchall()
                out["agents"] = [
                    {"agent_id": str(row[0]), "name": str(row[1] or row[0])} for row in rows
                ]
        if "providers" in tables:
            with contextlib.suppress(sqlite3.Error):
                rows = conn.execute(
                    "SELECT name, kind, base_url FROM providers ORDER BY id LIMIT 100"
                ).fetchall()
                out["providers"] = [
                    {
                        "name": str(row[0]),
                        "kind": str(row[1] or ""),
                        "base_url": str(row[2] or ""),
                    }
                    for row in rows
                ]
    finally:
        conn.close()
    return out


def _dir_usage(root: Path) -> tuple[int, int]:
    """Total bytes and file count under ``root``, skipping cache directories."""
    total = 0
    files = 0
    for current, dirs, names in os.walk(root):
        dirs[:] = [d for d in dirs if d not in COPY_SKIP_DIRS]
        for name in names:
            try:
                stat = os.stat(os.path.join(current, name), follow_symlinks=False)
            except OSError:
                continue
            total += stat.st_size
            files += 1
    return total, files


# ---------------------------------------------------------------------------
# Source model
# ---------------------------------------------------------------------------


@dataclass
class HappyClawSource:
    id: str
    kind: str  # "local" | "docker"
    label: str
    data_dir: str
    home: str = ""  # readable local directory (bind mount or local install)
    container: dict[str, str] | None = None
    db_file: str = ""
    version: str | None = None
    schema_version: int | None = None
    readable: bool = True
    is_target: bool = False
    warnings: list[str] = field(default_factory=list)
    stats: dict[str, int] = field(default_factory=dict)
    agents: list[dict[str, str]] = field(default_factory=list)
    providers: list[dict[str, str]] = field(default_factory=list)
    size_bytes: int = 0
    file_count: int = 0

    def to_dict(self) -> dict[str, Any]:
        return {
            "id": self.id,
            "kind": self.kind,
            "label": self.label,
            "home": self.home,
            "data_dir": self.data_dir,
            "container": self.container,
            "version": self.version,
            "schema_version": self.schema_version,
            "readable": self.readable,
            "is_target": self.is_target,
            "warnings": list(self.warnings),
            "stats": dict(self.stats),
            "agents": list(self.agents),
            "providers": list(self.providers),
            "size_bytes": self.size_bytes,
            "file_count": self.file_count,
        }


def _read_version(home: Path) -> str | None:
    for name in ("version", "VERSION"):
        path = home / name
        if path.is_file():
            with contextlib.suppress(OSError):
                text = path.read_text(encoding="utf-8-sig").strip().splitlines()
                if text:
                    return text[0].strip()[:40]
    return None


def _home_looks_like_happyclaw(home: Path) -> bool:
    """True when ``home`` is an HappyClaw-style data directory (not an HappyClaw one)."""
    if not home.is_dir():
        return False
    if (home / "happyclaw.db").is_file():
        return True
    if (home / "happyclaw.db").is_file():
        # A ``.happyclaw`` home is already the target product; anything else is
        # a snapshot from another install we can still read.
        return home.name != HAPPYCLAW_DIR_NAME
    cfg = _safe_json_load(home / "config.json")
    return bool(cfg and ((home / "agents").is_dir() or (home / "sessions").is_dir()))


def _build_local_source(
    home: Path,
    *,
    target_home: Path,
    kind: str = "local",
    container: dict[str, str] | None = None,
    label: str | None = None,
    data_dir: str | None = None,
    workdir: Path | None = None,
) -> HappyClawSource | None:
    """Inspect a readable HappyClaw home directory and build its source descriptor."""
    home = home.resolve()
    if _same_path(home, target_home):
        return None
    if not _home_looks_like_happyclaw(home):
        return None
    is_target = False
    warnings: list[str] = []
    _, db_warning = _read_config_db(home)
    if db_warning:
        warnings.append(db_warning)
    db_file = resolve_db_file(home)
    meta: dict[str, Any] = {
        "stats": dict.fromkeys(STATS_TABLES, 0),
        "agents": [],
        "providers": [],
        "schema_version": None,
        "warnings": [],
        "ok": False,
    }
    if db_file is not None:
        meta = _read_db_metadata(db_file, workdir)
    else:
        warnings.append("no_database")
    warnings.extend(meta["warnings"])
    size_bytes, file_count = _dir_usage(home)
    anchor = f"{home}|{data_dir or ''}|{(container or {}).get('id', '')}"
    return HappyClawSource(
        id=_source_id(kind, anchor),
        kind=kind,
        label=label or _display_path(home),
        data_dir=data_dir or str(home),
        home=str(home),
        container=container,
        db_file=str(db_file) if db_file else "",
        version=_read_version(home),
        schema_version=meta["schema_version"],
        readable=True,
        is_target=is_target,
        warnings=warnings,
        stats=meta["stats"],
        agents=meta["agents"],
        providers=meta["providers"],
        size_bytes=size_bytes,
        file_count=file_count,
    )


# ---------------------------------------------------------------------------
# Local discovery
# ---------------------------------------------------------------------------


def default_local_candidates() -> list[Path]:
    """Common HappyClaw data directories on this device."""
    candidates: list[Path] = []
    for env_key in ("HAPPYCLAW_HOME", "HAPPYCLAW_MIGRATION_SOURCE"):
        raw = os.environ.get(env_key, "").strip()
        if raw:
            candidates.append(Path(raw).expanduser())
    extra = os.environ.get("HAPPYCLAW_MIGRATION_SCAN_ROOTS", "").strip()
    if extra:
        for item in extra.split(os.pathsep):
            if item.strip():
                candidates.append(Path(item.strip()).expanduser())
    user_home = Path.home()
    candidates.append(user_home / HAPPYCLAW_DIR_NAME)
    if os.name == "nt":
        users_root = Path(os.environ.get("SYSTEMDRIVE", "C:") + "\\Users")
        with contextlib.suppress(OSError):
            if users_root.is_dir():
                for child in sorted(users_root.iterdir()):
                    if child.is_dir():
                        candidates.append(child / HAPPYCLAW_DIR_NAME)
        with contextlib.suppress(OSError):
            candidates.append(Path("C:/data") / HAPPYCLAW_DIR_NAME)
    else:
        candidates.append(Path("/root") / HAPPYCLAW_DIR_NAME)
        for base in (Path("/home"), Path("/data")):
            with contextlib.suppress(OSError):
                if base.is_dir():
                    for child in sorted(base.iterdir()):
                        if child.is_dir():
                            candidates.append(child / HAPPYCLAW_DIR_NAME)
    # De-duplicate while keeping order.
    seen: set[str] = set()
    unique: list[Path] = []
    for path in candidates:
        key = _norm(path)
        if key not in seen:
            seen.add(key)
            unique.append(path)
    return unique


def scan_local_sources(
    target_home: Path,
    *,
    extra_paths: list[Path] | None = None,
    workdir: Path | None = None,
) -> list[HappyClawSource]:
    sources: list[HappyClawSource] = []
    candidates = list(default_local_candidates())
    if extra_paths:
        candidates = [*extra_paths, *candidates]
    seen: set[str] = set()
    for candidate in candidates:
        key = _norm(candidate)
        if key in seen:
            continue
        seen.add(key)
        source = _build_local_source(candidate, target_home=target_home, workdir=workdir)
        if source is not None:
            sources.append(source)
    return sources


# ---------------------------------------------------------------------------
# Docker discovery
# ---------------------------------------------------------------------------


@dataclass(frozen=True)
class _DockerResult:
    returncode: int
    stdout: str
    stderr: str


def _run_docker(args: list[str], *, timeout: int = _DOCKER_TIMEOUT) -> _DockerResult:
    """Run the docker CLI; missing binary / timeout / daemon down become results."""
    binary = shutil.which("docker")
    if not binary:
        return _DockerResult(127, "", "docker CLI not found")
    try:
        proc = subprocess.run(
            [binary, *args],
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=timeout,
            check=False,
        )
    except subprocess.TimeoutExpired:
        return _DockerResult(124, "", "docker command timed out")
    except OSError as exc:
        return _DockerResult(1, "", str(exc))
    return _DockerResult(proc.returncode, proc.stdout or "", proc.stderr or "")


def _docker_cp_from(cid: str, source_path: str, dest: Path) -> bool:
    dest.parent.mkdir(parents=True, exist_ok=True)
    result = _run_docker(
        ["cp", f"{cid}:{source_path}", str(dest)], timeout=_DOCKER_COPY_TIMEOUT
    )
    return result.returncode == 0 and dest.exists()


def _docker_env(info: dict[str, Any]) -> dict[str, str]:
    env: dict[str, str] = {}
    for entry in (info.get("Config") or {}).get("Env") or []:
        if isinstance(entry, str) and "=" in entry:
            key, value = entry.split("=", 1)
            env[key] = value
    return env


def _container_mounts(info: dict[str, Any]) -> list[dict[str, str]]:
    out: list[dict[str, str]] = []
    for raw in info.get("Mounts") or []:
        if not isinstance(raw, dict):
            continue
        out.append(
            {
                "type": str(raw.get("Type") or ""),
                "name": str(raw.get("Name") or ""),
                "source": str(raw.get("Source") or ""),
                "destination": str(raw.get("Destination") or ""),
            }
        )
    return out


def _detect_happyclaw_container(info: dict[str, Any]) -> bool:
    config = info.get("Config") or {}
    image = str(config.get("Image") or "").lower()
    name = str(info.get("Name") or "").lower()
    labels = config.get("Labels") or {}
    label_text = " ".join(str(v) for v in labels.values()).lower() if isinstance(labels, dict) else ""
    if "happyclaw" in image or "happyclaw" in name or "happyclaw" in label_text:
        return True
    env = _docker_env(info)
    if any(key.startswith("HAPPYCLAW_") for key in env):
        return True
    for mount in _container_mounts(info):
        dest = mount["destination"].lower().rstrip("/")
        if dest.endswith("/.happyclaw") or dest.endswith("/.happyclaw"):
            return True
    return False


def _container_data_dir(info: dict[str, Any]) -> str:
    env = _docker_env(info)
    for key in ("HAPPYCLAW_HOME", "HAPPYCLAW_HOME"):
        if env.get(key):
            return env[key].rstrip("/") or "/"
    mounts = _container_mounts(info)
    for mount in mounts:
        dest = mount["destination"].rstrip("/")
        if dest.endswith("/.happyclaw") or dest.endswith("/.happyclaw"):
            return dest
    home_dir = (env.get("HOME") or "/root").rstrip("/") or "/root"
    for candidate in (f"{home_dir}/.happyclaw", f"{home_dir}/.happyclaw", "/data/.happyclaw"):
        for mount in mounts:
            if mount["destination"].rstrip("/") == candidate:
                return candidate
    return f"{home_dir}/.happyclaw"


def _volume_mountpoint(name: str) -> str | None:
    result = _run_docker(["volume", "inspect", name])
    if result.returncode != 0:
        return None
    try:
        data = json.loads(result.stdout)
    except ValueError:
        return None
    if isinstance(data, list) and data and isinstance(data[0], dict):
        mountpoint = data[0].get("Mountpoint")
        return str(mountpoint) if mountpoint else None
    return None


def _probe_container_files(cid: str, data_dir: str, dest: Path) -> bool:
    """Copy the DB/config files out of a container into ``dest`` for inspection."""
    found = False
    base = data_dir.rstrip("/") or "/"
    for name in _DOCKER_PROBE_FILES:
        target = dest / name
        if _docker_cp_from(cid, f"{base}/{name}", target):
            found = True
    return found


def _build_container_source(
    info: dict[str, Any], *, target_home: Path, workdir: Path
) -> HappyClawSource | None:
    cid = str(info.get("Id") or "")
    if not cid:
        return None
    config = info.get("Config") or {}
    name = str(info.get("Name") or "").lstrip("/") or cid[:12]
    image = str(config.get("Image") or "")
    data_dir = _container_data_dir(info)
    container = {
        "id": cid[:12],
        "name": name,
        "image": image,
        "status": str((info.get("State") or {}).get("Status") or ""),
    }
    # 1) Readable bind mount / volume mountpoint: inspect directly.
    for mount in _container_mounts(info):
        if mount["destination"].rstrip("/") != data_dir.rstrip("/"):
            continue
        host_dir: Path | None = None
        if mount["type"] == "bind" and mount["source"]:
            host_dir = Path(mount["source"])
        elif mount["type"] == "volume" and mount["name"]:
            mountpoint = _volume_mountpoint(mount["name"])
            if mountpoint:
                host_dir = Path(mountpoint)
        if host_dir is not None and host_dir.is_dir():
            source = _build_local_source(
                host_dir,
                target_home=target_home,
                kind="docker",
                container=container,
                label=f"{name} · {image}" if image else name,
                data_dir=data_dir,
                workdir=workdir,
            )
            if source is not None:
                source.container = container
                return source
    # 2) Named volume or unreadable host path: probe through ``docker cp``.
    probe_dir = Path(tempfile.mkdtemp(prefix=f"happyclaw-probe-{cid[:8]}-", dir=str(workdir)))
    if not _probe_container_files(cid, data_dir, probe_dir):
        return None
    _, db_warning = _read_config_db(probe_dir)
    db_file = resolve_db_file(probe_dir)
    if db_file is None:
        return None
    meta = _read_db_metadata(db_file, workdir)
    warnings: list[str] = []
    if db_warning:
        warnings.append(db_warning)
    warnings.extend(meta["warnings"])
    anchor = f"docker|{cid}|{data_dir}"
    return HappyClawSource(
        id=_source_id("docker", anchor),
        kind="docker",
        label=f"{name} · {image}" if image else name,
        data_dir=data_dir,
        home="",
        container=container,
        db_file="",
        version=_read_version(probe_dir),
        schema_version=meta["schema_version"],
        readable=True,
        is_target=False,
        warnings=warnings,
        stats=meta["stats"],
        agents=meta["agents"],
        providers=meta["providers"],
        size_bytes=0,
        file_count=0,
    )


def scan_docker_sources(
    target_home: Path, *, workdir: Path
) -> tuple[list[HappyClawSource], list[dict[str, str]]]:
    """List HappyClaw containers (running or stopped) and inspect their data."""
    warnings: list[dict[str, str]] = []
    result = _run_docker(["ps", "-a", "--no-trunc", "--format", _DOCKER_PS_FORMAT])
    if result.returncode != 0:
        warnings.append({"code": "docker_unavailable", "detail": result.stderr.strip()[:300]})
        return [], warnings
    ids: list[str] = []
    for line in result.stdout.splitlines():
        line = line.strip()
        if not line:
            continue
        try:
            row = json.loads(line)
        except ValueError:
            continue
        cid = str(row.get("ID") or "").strip()
        if cid:
            ids.append(cid)
    if not ids:
        return [], warnings
    inspect = _run_docker(["inspect", *ids])
    if inspect.returncode != 0:
        warnings.append({"code": "docker_scan_failed", "detail": inspect.stderr.strip()[:300]})
        return [], warnings
    try:
        infos = json.loads(inspect.stdout)
    except ValueError:
        warnings.append({"code": "docker_scan_failed", "detail": "invalid inspect output"})
        return [], warnings
    if not isinstance(infos, list):
        return [], warnings
    sources: list[HappyClawSource] = []
    for info in infos:
        if not isinstance(info, dict) or not _detect_happyclaw_container(info):
            continue
        try:
            source = _build_container_source(info, target_home=target_home, workdir=workdir)
        except OSError as exc:
            logger.exception("failed inspecting container %s", info.get("Id"))
            warnings.append({"code": "docker_scan_failed", "detail": str(exc)[:300]})
            continue
        if source is not None:
            sources.append(source)
    return sources, warnings


# ---------------------------------------------------------------------------
# Scan entry point + registry
# ---------------------------------------------------------------------------

_SCANNED: dict[str, HappyClawSource] = {}


def scan_happyclaw_sources(
    *,
    target_home: Path,
    extra_paths: list[Path] | None = None,
    include_docker: bool = True,
) -> dict[str, Any]:
    """Scan local directories and Docker containers for HappyClaw data."""
    target_home = target_home.resolve()
    workdir = Path(tempfile.mkdtemp(prefix="happyclaw-scan-"))
    warnings: list[dict[str, str]] = []
    sources: list[HappyClawSource] = []
    try:
        sources.extend(
            scan_local_sources(target_home, extra_paths=extra_paths, workdir=workdir)
        )
        if include_docker:
            docker_sources, docker_warnings = scan_docker_sources(target_home, workdir=workdir)
            sources.extend(docker_sources)
            warnings.extend(docker_warnings)
    finally:
        shutil.rmtree(workdir, ignore_errors=True)
    # Drop duplicates (same data dir reachable as local dir and bind mount).
    unique: list[HappyClawSource] = []
    seen: set[str] = set()
    for source in sources:
        key = _norm(source.home) if source.home else f"docker:{source.id}"
        if key in seen:
            continue
        seen.add(key)
        unique.append(source)
    _SCANNED.clear()
    _SCANNED.update({source.id: source for source in unique})
    return {
        "sources": [source.to_dict() for source in unique],
        "warnings": warnings,
        "scanned_at": int(time.time()),
        "target": _target_summary(target_home),
    }


def _target_summary(target_home: Path) -> dict[str, Any]:
    from happyclaw.infra.utils.paths import PathLayout

    paths = PathLayout(target_home)
    summary: dict[str, Any] = {
        "home": str(target_home),
        "has_data": False,
        "agents": 0,
        "threads": 0,
        "users": 0,
    }
    db_path = paths.db
    if not db_path.is_file():
        return summary
    try:
        conn = _open_ro(db_path)
    except (sqlite3.Error, OSError):
        return summary
    try:
        tables = _table_names(conn)
        summary["agents"] = _count(conn, tables, "agents")
        summary["threads"] = _count(conn, tables, "threads")
        summary["users"] = _count(conn, tables, "users")
        summary["has_data"] = bool(summary["agents"] or summary["threads"] or summary["users"])
    finally:
        conn.close()
    return summary


def resolve_happyclaw_source(source_id: str, *, target_home: Path) -> HappyClawSource | None:
    """Resolve a source id from the last scan, re-scanning if it is unknown."""
    source = _SCANNED.get(source_id)
    if source is not None:
        if source.home and not Path(source.home).is_dir():
            return None
        return source
    scan_happyclaw_sources(target_home=target_home)
    return _SCANNED.get(source_id)


def build_source_detail(source: HappyClawSource, *, target_home: Path) -> dict[str, Any]:
    """Preview payload: what the source holds and what migration would replace."""
    dirs: list[dict[str, Any]] = []
    if source.home:
        root = Path(source.home)
        for name in MIGRATED_DIRS:
            path = root / name
            if path.is_dir():
                size, files = _dir_usage(path)
                dirs.append({"name": name, "size_bytes": size, "file_count": files})
    return {
        "source": source.to_dict(),
        "assets": dirs,
        "target": _target_summary(target_home),
        "replaces_target": True,
        "backup": True,
        "warnings": list(source.warnings),
    }


# ---------------------------------------------------------------------------
# Migration engine
# ---------------------------------------------------------------------------


def _path_variants(old_prefix: str, new_prefix: str) -> list[tuple[str, str]]:
    """Spellings a stored path may use: native, POSIX, and JSON-escaped."""
    old = old_prefix.rstrip("\\/")
    new = new_prefix.rstrip("\\/")
    if not old or old in ("/", "\\"):
        return []
    pairs: list[tuple[str, str]] = []
    seen: set[str] = set()

    def add(o: str, n: str) -> None:
        if o and o != n and o not in seen:
            seen.add(o)
            pairs.append((o, n))

    old_posix = old.replace("\\", "/")
    new_posix = new.replace("\\", "/")
    add(old, new)
    add(old_posix, new_posix)
    add(old.replace("\\", "\\\\"), new.replace("\\", "\\\\"))
    add(old_posix.replace("\\", "\\\\"), new_posix.replace("\\", "\\\\"))
    return pairs


def _rewrite_source_paths(
    conn: sqlite3.Connection, old_prefixes: list[str], new_prefix: str
) -> int:
    """Rewrite stored source-home paths to the target home; returns rows touched."""
    tables = _table_names(conn)
    touched = 0
    for table, column in PATH_COLUMNS:
        if table not in tables:
            continue
        columns = {str(row[1]) for row in conn.execute(f'PRAGMA table_info("{table}")')}
        if column not in columns:
            continue
        for old in old_prefixes:
            for o, n in _path_variants(old, new_prefix):
                cursor = conn.execute(
                    f'UPDATE "{table}" SET "{column}" = replace("{column}", ?, ?) '
                    f'WHERE instr("{column}", ?) > 0',
                    (o, n, o),
                )
                touched += max(cursor.rowcount, 0)
    return touched


def _create_target_backup(target_home: Path, target_db_path: Path, source: HappyClawSource) -> Path:
    stamp = time.strftime("%Y%m%d-%H%M%S")
    root = target_home / BACKUP_ROOT_NAME
    root.mkdir(parents=True, exist_ok=True)
    backup_dir = root / f"happyclaw-{stamp}"
    suffix = 1
    while backup_dir.exists():
        suffix += 1
        backup_dir = root / f"happyclaw-{stamp}-{suffix}"
    backup_dir.mkdir(parents=True, exist_ok=True)
    if target_db_path.is_file():
        _copy_sqlite(target_db_path, backup_dir / "happyclaw.db")
    config_file = target_home / "config.json"
    if config_file.is_file():
        shutil.copy2(config_file, backup_dir / "config.json")
    manifest = {
        "created_at": int(time.time()),
        "source": {"id": source.id, "kind": source.kind, "data_dir": source.data_dir},
        "target_home": str(target_home),
        "target_db": str(target_db_path),
        "target": _target_summary(target_home),
    }
    (backup_dir / "manifest.json").write_text(
        json.dumps(manifest, ensure_ascii=False, indent=2), encoding="utf-8"
    )
    return backup_dir


def _copy_assets(
    source_home: Path, target_home: Path, progress: Callable[[str, int, int], None] | None = None
) -> dict[str, Any]:
    """Copy user-facing asset directories and files into the target home."""
    copied: list[dict[str, Any]] = []
    errors: list[dict[str, str]] = []

    def ignore(_directory: str, names: list[str]) -> set[str]:
        return {name for name in names if name in COPY_SKIP_DIRS}

    entries = [name for name in MIGRATED_DIRS if (source_home / name).is_dir()]
    total = len(entries) + len([f for f in MIGRATED_FILES if (source_home / f).is_file()])
    index = 0
    for name in entries:
        src = source_home / name
        dst = target_home / name
        try:
            size, files = _dir_usage(src)
            dst.mkdir(parents=True, exist_ok=True)
            shutil.copytree(src, dst, dirs_exist_ok=True, ignore=ignore)
            copied.append({"name": name, "size_bytes": size, "file_count": files})
        except OSError as exc:
            logger.exception("failed copying %s", src)
            errors.append({"name": name, "error": str(exc)[:300]})
        index += 1
        if progress:
            progress("files", index, max(total, 1))
    for name in MIGRATED_FILES:
        src = source_home / name
        if not src.is_file():
            continue
        try:
            shutil.copy2(src, target_home / name)
            copied.append({"name": name, "size_bytes": src.stat().st_size, "file_count": 1})
        except OSError as exc:
            errors.append({"name": name, "error": str(exc)[:300]})
        index += 1
        if progress:
            progress("files", index, max(total, 1))
    return {"copied": copied, "errors": errors}


def _quote_ident(name: str) -> str:
    return '"' + name.replace('"', '""') + '"'


def _import_database(target_db: Any, staging_path: Path) -> dict[str, int]:
    """Replace every shared table in the live DB with the staging snapshot.

    Runs under the pool lock (``connect()`` holds it) with foreign keys turned
    off, inside one transaction, so readers never see a half-copied database.
    """
    counts: dict[str, int] = {}
    with target_db.connect() as conn:
        conn.execute("PRAGMA foreign_keys = OFF")
        try:
            conn.execute("ATTACH DATABASE ? AS happyclaw_src", (str(staging_path),))
            try:
                conn.execute("BEGIN IMMEDIATE")
                try:
                    target_tables = {
                        str(row[0])
                        for row in conn.execute(
                            "SELECT name FROM main.sqlite_master WHERE type='table'"
                        )
                    }
                    source_tables = [
                        str(row[0])
                        for row in conn.execute(
                            "SELECT name FROM happyclaw_src.sqlite_master "
                            "WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name"
                        )
                    ]
                    for table in source_tables:
                        if table not in target_tables:
                            continue
                        target_cols = [
                            str(row[1]) for row in conn.execute(f"PRAGMA main.table_info({_quote_ident(table)})")
                        ]
                        source_cols = {
                            str(row[1])
                            for row in conn.execute(f"PRAGMA happyclaw_src.table_info({_quote_ident(table)})")
                        }
                        columns = [col for col in target_cols if col in source_cols]
                        if not columns:
                            continue
                        col_sql = ", ".join(_quote_ident(col) for col in columns)
                        quoted = _quote_ident(table)
                        conn.execute(f"DELETE FROM main.{quoted}")
                        conn.execute(
                            f"INSERT INTO main.{quoted} ({col_sql}) "
                            f"SELECT {col_sql} FROM happyclaw_src.{quoted}"
                        )
                        row = conn.execute(f"SELECT COUNT(*) FROM main.{quoted}").fetchone()
                        counts[table] = int(row[0]) if row else 0
                    if "sqlite_sequence" in target_tables:
                        conn.execute("DELETE FROM main.sqlite_sequence")
                        with contextlib.suppress(sqlite3.Error):
                            conn.execute(
                                "INSERT INTO main.sqlite_sequence(name, seq) "
                                "SELECT name, seq FROM happyclaw_src.sqlite_sequence"
                            )
                    conn.execute("COMMIT")
                except Exception:
                    conn.execute("ROLLBACK")
                    raise
            finally:
                conn.execute("DETACH DATABASE happyclaw_src")
        finally:
            conn.execute("PRAGMA foreign_keys = ON")
    return counts


def _integrity_ok(db_path: Path) -> bool:
    try:
        conn = sqlite3.connect(str(db_path))
        try:
            row = conn.execute("PRAGMA integrity_check").fetchone()
            return bool(row and str(row[0]).lower() == "ok")
        finally:
            conn.close()
    except sqlite3.Error:
        return False


def _materialize_docker_home(source: HappyClawSource, dest: Path) -> Path:
    """Bring a container's data directory onto local disk for migration."""
    if source.home and Path(source.home).is_dir():
        return Path(source.home)
    if source.kind != "docker" or not source.container:
        raise HappyClawMigrationError("source_unreadable", "source directory is not readable")
    cid = source.container.get("id") or ""
    if not cid:
        raise HappyClawMigrationError("source_unreadable", "container id missing")
    dest.mkdir(parents=True, exist_ok=True)
    base = source.data_dir.rstrip("/") or "/"
    result = _run_docker(["cp", f"{cid}:{base}/.", str(dest)], timeout=_DOCKER_COPY_TIMEOUT)
    if result.returncode != 0 or not any(dest.iterdir()):
        raise HappyClawMigrationError(
            "docker_copy_failed",
            f"docker cp failed: {result.stderr.strip()[:300] or 'no files copied'}",
        )
    return dest


def migrate_happyclaw_source(
    source: HappyClawSource,
    *,
    target_home: Path,
    target_db: Any,
    target_db_path: Path,
    progress: ProgressFn | None = None,
) -> dict[str, Any]:
    """One-shot migration of ``source`` into ``target_home``.

    ``target_db`` is the live control-plane pool; rows are replaced atomically
    after the staging database and assets are ready.  Returns a JSON-safe report.
    """

    def report_progress(stage: str, message: str, percent: int) -> None:
        if progress:
            progress(stage, message, percent)

    target_home = target_home.resolve()
    target_db_path = Path(target_db_path)
    started = time.time()
    report_progress("validate", "validating source", 2)
    if not source.readable:
        raise HappyClawMigrationError("source_unreadable", "source is not readable")
    if source.home and _same_path(source.home, target_home):
        raise HappyClawMigrationError("same_as_target", "source and target are the same directory")
    if "postgres_source" in source.warnings:
        raise HappyClawMigrationError(
            "postgres_unsupported", "PostgreSQL-backed HappyClaw sources cannot be migrated directly"
        )

    workdir = Path(tempfile.mkdtemp(prefix="happyclaw-happyclaw-migrate-"))
    staging_pool: Any | None = None
    try:
        report_progress("snapshot", "reading source data", 8)
        source_home = _materialize_docker_home(source, workdir / "source")
        source_db = resolve_db_file(source_home)
        if source_db is None:
            raise HappyClawMigrationError("no_database", "no HappyClaw database found in the source")
        staging_db = workdir / "staging.db"
        _copy_sqlite(source_db, staging_db)

        # Bring the copied database to the current HappyClaw schema and adopt
        # the local owner, then point stored paths at the target home.
        from happyclaw.infra.db.migrate import run_migrations  # noqa: PLC0415
        from happyclaw.infra.db.pool import SqlitePool  # noqa: PLC0415

        staging_pool = SqlitePool(staging_db)
        run_migrations(staging_pool)
        old_prefixes = [source.data_dir]
        if source.home:
            old_prefixes.append(source.home)
        with staging_pool.transaction() as conn:
            rewritten = _rewrite_source_paths(conn, old_prefixes, str(target_home))
        staging_pool.close()
        staging_pool = None
        if not _integrity_ok(staging_db):
            raise HappyClawMigrationError("integrity_failed", "staged database failed integrity check")
        staging_counts = _count_staging_tables(staging_db)
        report_progress("snapshot", "source snapshot ready", 18)

        report_progress("backup", "backing up current HappyClaw data", 22)
        backup_dir = _create_target_backup(target_home, target_db_path, source)
        report_progress("backup", f"backup written to {backup_dir}", 28)

        report_progress("files", "copying workspaces and assets", 30)
        files_report = _copy_assets(
            source_home,
            target_home,
            progress=lambda _stage, i, total: report_progress(
                "files", f"copying assets ({i}/{total})", 30 + int(25 * i / max(total, 1))
            ),
        )
        report_progress("files", "assets copied", 56)

        report_progress("database", "importing database", 60)
        table_counts = _import_database(target_db, staging_db)
        run_migrations(target_db)
        report_progress("database", "database imported", 88)

        report_progress("verify", "verifying migrated data", 92)
        verify_counts = _verify_target_counts(target_db)
        missing = {
            table: (expected, verify_counts.get(table, 0))
            for table, expected in staging_counts.items()
            if table in ("agents", "threads", "thread_messages", "providers")
            and verify_counts.get(table, 0) != expected
        }
        if missing:
            raise HappyClawMigrationError(
                "verify_failed", f"row counts differ after import: {missing}"
            )
        report_progress("verify", "migration complete", 100)
        return {
            "source_id": source.id,
            "source_kind": source.kind,
            "source_data_dir": source.data_dir,
            "target_home": str(target_home),
            "backup_dir": str(backup_dir),
            "files": files_report,
            "tables": {k: v for k, v in table_counts.items() if v},
            "stats": {k: verify_counts.get(k, 0) for k in STATS_TABLES},
            "paths_rewritten": rewritten,
            "elapsed_seconds": round(time.time() - started, 2),
        }
    except HappyClawMigrationError:
        raise
    except Exception as exc:  # noqa: BLE001 - surface as a stable migration failure
        logger.exception("HappyClaw migration failed")
        raise HappyClawMigrationError("migration_failed", str(exc)[:500]) from exc
    finally:
        if staging_pool is not None:
            with contextlib.suppress(Exception):
                staging_pool.close()
        shutil.rmtree(workdir, ignore_errors=True)


def _count_staging_tables(staging_path: Path) -> dict[str, int]:
    conn = sqlite3.connect(str(staging_path))
    try:
        tables = _table_names(conn)
        return {name: _count(conn, tables, name) for name in STATS_TABLES}
    finally:
        conn.close()


def _verify_target_counts(target_db: Any) -> dict[str, int]:
    with target_db.connect() as conn:
        tables = _table_names(conn)
        return {name: _count(conn, tables, name) for name in STATS_TABLES}


def jobs_dir(target_home: Path) -> Path:
    out = Path(target_home) / JOBS_DIR_NAME
    out.mkdir(parents=True, exist_ok=True)
    return out


def safe_job_filename(job_id: str) -> str:
    return re.sub(r"[^A-Za-z0-9_-]", "_", job_id)[:80] or "job"


def write_job_record(target_home: Path, job: dict[str, Any]) -> None:
    with contextlib.suppress(OSError):
        path = jobs_dir(target_home) / f"{safe_job_filename(str(job.get('job_id', '')))}.json"
        tmp = path.with_suffix(".json.tmp")
        tmp.write_text(json.dumps(job, ensure_ascii=False, indent=2), encoding="utf-8")
        tmp.replace(path)


