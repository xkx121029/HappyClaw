"""Self-evolution switches.

Every switch is a process-level environment variable evaluated from memory only.
Callers must check the switch *before* importing the heavier implementation
modules so a disabled capability costs nothing beyond one dictionary lookup.

``HAPPYCLAW_EVOLUTION`` gates the proposal loop (default **on**: it never writes
without an explicit user approval). ``HAPPYCLAW_EVOLUTION_CODE`` gates the code
sandbox (default **off**: it copies a repository and runs build commands).
"""

from __future__ import annotations

import os
from pathlib import Path

_TRUTHY = frozenset({"1", "true", "yes", "on"})
_FALSY = frozenset({"0", "false", "no", "off"})

EVOLUTION_ENV = "HAPPYCLAW_EVOLUTION"
CODE_ENV = "HAPPYCLAW_EVOLUTION_CODE"
CODE_ROOT_ENV = "HAPPYCLAW_EVOLUTION_CODE_ROOT"


def _flag(name: str, *, default: bool) -> bool:
    raw = os.environ.get(name)
    if raw is None or not raw.strip():
        return default
    value = raw.strip().lower()
    if value in _TRUTHY:
        return True
    if value in _FALSY:
        return False
    return default


def evolution_enabled() -> bool:
    """Return whether the proposal loop is available. Defaults to on."""
    return _flag(EVOLUTION_ENV, default=True)


def code_lab_enabled() -> bool:
    """Return whether the code sandbox is available. Defaults to off."""
    return _flag(CODE_ENV, default=False)


def code_lab_root() -> Path | None:
    """Return the repository the sandbox may copy, or ``None`` when unset."""
    raw = (os.environ.get(CODE_ROOT_ENV) or "").strip()
    if not raw:
        return None
    return Path(raw).expanduser()


__all__ = [
    "CODE_ENV",
    "CODE_ROOT_ENV",
    "EVOLUTION_ENV",
    "code_lab_enabled",
    "code_lab_root",
    "evolution_enabled",
]
