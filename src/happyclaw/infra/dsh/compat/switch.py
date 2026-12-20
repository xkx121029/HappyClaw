"""Switches for the DSH compatibility adapter.

Two opt-ins mirror the existing exec stage: ``HAPPYCLAW_DSH_COMPAT`` turns the
adapter on, and ``HAPPYCLAW_DSH_COMPAT_PLUGINS`` names the bundles allowed to run.
An empty allow-list means "inventory only" when the env switch alone turns the
adapter on: plugins can be classified but no Node process is started.

The persisted ``plugins.dsh.runtime`` preference (loaded at boot through
:func:`set_runtime_override`) is the UI-facing equivalent of the env switch. An
explicitly set env variable always wins, so an operator can still hard-disable
the adapter. When the preference is what turned the adapter on, an empty
allow-list means "any installed bundle may mount on demand"; the per-agent
plugin switches decide what each conversation actually sees.
"""

from __future__ import annotations

import os

ENV_COMPAT = "HAPPYCLAW_DSH_COMPAT"
ENV_PLUGINS = "HAPPYCLAW_DSH_COMPAT_PLUGINS"

_TRUTHY = frozenset({"1", "true", "yes", "on"})

# Process-level value loaded from settings at boot; None = no preference.
_RUNTIME_OVERRIDE: bool | None = None


def set_runtime_override(enabled: bool | None) -> None:
    """Install the persisted runtime preference for this process."""

    global _RUNTIME_OVERRIDE
    _RUNTIME_OVERRIDE = enabled


def runtime_override() -> bool | None:
    return _RUNTIME_OVERRIDE


def _flag(name: str) -> bool:
    return os.environ.get(name, "").strip().lower() in _TRUTHY


def compat_enabled() -> bool:
    """True only when the host opted into the adapter."""

    raw = os.environ.get(ENV_COMPAT, "")
    if raw.strip():
        # An explicitly present env value is authoritative, including "0".
        return _flag(ENV_COMPAT)
    return bool(_RUNTIME_OVERRIDE)


def allowed_plugins(raw: str | None = None) -> frozenset[str]:
    """Parse ``HAPPYCLAW_DSH_COMPAT_PLUGINS``: comma-separated canonical ids."""

    value = os.environ.get(ENV_PLUGINS, "") if raw is None else raw
    return frozenset(part.strip() for part in value.split(",") if part.strip())


def _native_of(plugin_id: str) -> str:
    text = plugin_id.strip()
    return text[4:] if text.startswith("dsh:") else text


def plugin_allowed(plugin_id: str, raw: str | None = None) -> bool:
    """Whether a plugin id is covered by the allow-list.

    ``dsh:*`` grants every DSH bundle; a bare native id (``dsh-auto-memory``)
    and the canonical form (``dsh:dsh-auto-memory``) are equivalent.
    """

    if not compat_enabled():
        return False
    allowed = allowed_plugins(raw)
    native = _native_of(plugin_id)
    if allowed:
        return "*" in allowed or "dsh:*" in allowed or native in allowed
    # Empty allow-list: only the UI-facing runtime preference may open the
    # adapter to on-demand mounting. The env-only mode stays inventory-only.
    return _RUNTIME_OVERRIDE is True


__all__ = [
    "ENV_COMPAT",
    "ENV_PLUGINS",
    "allowed_plugins",
    "compat_enabled",
    "plugin_allowed",
    "runtime_override",
    "set_runtime_override",
]
