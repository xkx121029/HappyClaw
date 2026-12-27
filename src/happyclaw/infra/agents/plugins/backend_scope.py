"""Plugin backend selection shared by HappyClaw and DSH plugins.

The effective backend is resolved per turn from four scopes. A more specific
scope always wins:

    thread -> agent -> project -> global -> default

Values live in the existing global ``settings`` KV table, so adding this feature
needs no schema migration:

    plugins.backend.global
    plugins.backend.project.<project_id>
    plugins.backend.agent.<agent_id>
    plugins.backend.thread.<thread_id>

Invalid values are ignored (and reported) instead of aborting the turn: a typo
must never make chat unusable. A missing database degrades to the default.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any, Literal

PluginBackend = Literal["happyclaw", "dsh", "fusion"]

PLUGIN_BACKENDS: tuple[str, ...] = ("happyclaw", "dsh", "fusion")
DEFAULT_PLUGIN_BACKEND: str = "happyclaw"

BACKEND_KEY_ROOT = "plugins.backend"
BACKEND_GLOBAL_KEY = f"{BACKEND_KEY_ROOT}.global"
BACKEND_PROJECT_PREFIX = f"{BACKEND_KEY_ROOT}.project."
BACKEND_AGENT_PREFIX = f"{BACKEND_KEY_ROOT}.agent."
BACKEND_THREAD_PREFIX = f"{BACKEND_KEY_ROOT}.thread."

DSH_RUNTIME_KEY = "plugins.dsh.runtime"

SCOPES: tuple[str, ...] = ("global", "project", "agent", "thread")

_TRUTHY = frozenset({"1", "true", "yes", "on"})
_FALSEY = frozenset({"0", "false", "no", "off"})

# Process-level snapshot of ``plugins.backend.*`` loaded at boot. Graph builds
# run on the event loop and must not touch SQLite; API writes update the cache.
_CACHE: tuple[int, dict[str, str]] | None = None


def load_backend_cache(settings_repo: Any) -> None:
    """Snapshot every override once, at boot, for lock-free reads."""

    global _CACHE
    _CACHE = (id(settings_repo), list_backend_overrides(settings_repo, allow_db=True))


def reset_backend_cache() -> None:
    global _CACHE
    _CACHE = None


def _cached(settings_repo: Any) -> dict[str, str] | None:
    if _CACHE is None or settings_repo is None:
        return None
    return _CACHE[1] if _CACHE[0] == id(settings_repo) else None


def _cache_set(settings_repo: Any, key: str, value: str | None) -> None:
    cached = _cached(settings_repo)
    if cached is None:
        return
    if value is None:
        cached.pop(key, None)
    else:
        cached[key] = value


def normalize_backend(value: object) -> str | None:
    """Return a canonical backend mode, or None when the value is not one."""

    text = str(value or "").strip().lower()
    return text if text in PLUGIN_BACKENDS else None


def backend_includes_happyclaw(mode: str) -> bool:
    return mode in ("happyclaw", "fusion")


def backend_includes_dsh(mode: str) -> bool:
    return mode in ("dsh", "fusion")


@dataclass(frozen=True)
class BackendResolution:
    """Effective backend plus where it came from."""

    mode: str = DEFAULT_PLUGIN_BACKEND
    source: str = "default"
    scope_id: str | None = None
    ignored: tuple[tuple[str, str], ...] = ()

    def to_dict(self) -> dict[str, Any]:
        return {
            "mode": self.mode,
            "source": self.source,
            "scope_id": self.scope_id,
            "ignored": [{"scope": scope, "value": value} for scope, value in self.ignored],
        }


def _read(settings_repo: Any, key: str, *, allow_db: bool = True) -> str | None:
    if settings_repo is None:
        return None
    cached = _cached(settings_repo)
    if cached is not None:
        return cached.get(key)
    if not allow_db:
        return None
    try:
        value = settings_repo.get(key)
    except Exception:  # pragma: no cover - DB unavailable during bootstrap
        return None
    return value if isinstance(value, str) else None


def _key_for(scope: str, scope_id: str | None) -> str:
    if scope == "global":
        return BACKEND_GLOBAL_KEY
    cleaned = str(scope_id or "").strip()
    if not cleaned:
        raise ValueError(f"scope {scope!r} needs a scope_id")
    prefix = {
        "project": BACKEND_PROJECT_PREFIX,
        "agent": BACKEND_AGENT_PREFIX,
        "thread": BACKEND_THREAD_PREFIX,
    }[scope]
    return f"{prefix}{cleaned}"


def resolve_backend(
    settings_repo: Any,
    *,
    agent_id: str | None = None,
    thread_id: str | None = None,
    project_id: str | None = None,
    allow_db: bool = True,
) -> BackendResolution:
    """Resolve the effective backend for one conversation.

    ``allow_db=False`` is for graph builds on the event loop: it reads the
    boot-time snapshot only, never SQLite.
    """

    candidates: list[tuple[str, str | None]] = []
    if thread_id:
        candidates.append(("thread", str(thread_id)))
    if agent_id:
        candidates.append(("agent", str(agent_id)))
    if project_id:
        candidates.append(("project", str(project_id)))
    candidates.append(("global", None))

    ignored: list[tuple[str, str]] = []
    for scope, scope_id in candidates:
        try:
            key = _key_for(scope, scope_id)
        except ValueError:
            continue
        raw = _read(settings_repo, key, allow_db=allow_db)
        if raw is None or not str(raw).strip():
            continue
        mode = normalize_backend(raw)
        if mode is None:
            ignored.append((scope, str(raw)))
            continue
        return BackendResolution(
            mode=mode,
            source=scope,
            scope_id=scope_id,
            ignored=tuple(ignored),
        )
    return BackendResolution(ignored=tuple(ignored))


def resolve_backend_for_thread(
    settings_repo: Any,
    thread_repo: Any,
    *,
    agent_id: str,
    thread_id: str | None,
    allow_db: bool = True,
) -> BackendResolution:
    """Resolve a turn's backend, reading the project id from the thread row."""

    project_id: str | None = None
    if thread_id and thread_repo is not None:
        try:
            row = thread_repo.get(thread_id)
        except Exception:  # pragma: no cover - old schemas / DB unavailable
            row = None
        if row is not None:
            project_id = str(getattr(row, "project_id", "") or "") or None
            # A thread belongs to exactly one agent; ignore mismatched ids.
            if str(getattr(row, "agent_id", "") or "") not in ("", str(agent_id)):
                project_id = None
    return resolve_backend(
        settings_repo,
        agent_id=agent_id,
        thread_id=thread_id,
        project_id=project_id,
        allow_db=allow_db,
    )


def set_backend(
    settings_repo: Any,
    *,
    scope: str,
    mode: str,
    scope_id: str | None = None,
) -> str:
    """Persist one scope override; returns the stored mode."""

    normalized = normalize_backend(mode)
    if normalized is None:
        raise ValueError(f"mode must be one of {PLUGIN_BACKENDS}")
    if scope not in SCOPES:
        raise ValueError(f"scope must be one of {SCOPES}")
    key = _key_for(scope, scope_id)
    settings_repo.set(key, normalized)
    _cache_set(settings_repo, key, normalized)
    return normalized


def clear_backend(settings_repo: Any, *, scope: str, scope_id: str | None = None) -> None:
    if scope not in SCOPES:
        raise ValueError(f"scope must be one of {SCOPES}")
    key = _key_for(scope, scope_id)
    settings_repo.delete(key)
    _cache_set(settings_repo, key, None)


def list_backend_overrides(settings_repo: Any, *, allow_db: bool = True) -> dict[str, str]:
    """Return every stored override, keyed by full settings key."""

    if settings_repo is None:
        return {}
    cached = _cached(settings_repo)
    if cached is not None:
        return dict(cached)
    if not allow_db:
        return {}
    try:
        return dict(settings_repo.list_prefix(BACKEND_KEY_ROOT))
    except Exception:  # pragma: no cover - DB unavailable
        return {}


def dsh_runtime_preference(settings_repo: Any) -> bool | None:
    """Return the persisted DSH runtime preference, or None when unset."""

    if settings_repo is None:
        return None
    try:
        raw = settings_repo.get(DSH_RUNTIME_KEY)
    except Exception:  # pragma: no cover - DB unavailable
        return None
    if raw is None:
        return None
    text = str(raw).strip().lower()
    if text in _TRUTHY:
        return True
    if text in _FALSEY:
        return False
    return None


def set_dsh_runtime_preference(settings_repo: Any, enabled: bool | None) -> None:
    if enabled is None:
        settings_repo.delete(DSH_RUNTIME_KEY)
    else:
        settings_repo.set(DSH_RUNTIME_KEY, "1" if enabled else "0")


__all__ = [
    "BACKEND_AGENT_PREFIX",
    "BACKEND_GLOBAL_KEY",
    "BACKEND_KEY_ROOT",
    "BACKEND_PROJECT_PREFIX",
    "BACKEND_THREAD_PREFIX",
    "BackendResolution",
    "DEFAULT_PLUGIN_BACKEND",
    "DSH_RUNTIME_KEY",
    "PLUGIN_BACKENDS",
    "PluginBackend",
    "SCOPES",
    "backend_includes_dsh",
    "backend_includes_happyclaw",
    "clear_backend",
    "dsh_runtime_preference",
    "list_backend_overrides",
    "load_backend_cache",
    "normalize_backend",
    "reset_backend_cache",
    "resolve_backend",
    "resolve_backend_for_thread",
    "set_backend",
    "set_dsh_runtime_preference",
]
