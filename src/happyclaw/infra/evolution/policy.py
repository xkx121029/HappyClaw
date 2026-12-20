"""Self-evolution policy: trust level, budgets and the global pause switch.

The policy lives in the control-plane settings table under the ``evolution.``
namespace so it survives restarts and can be edited from the dashboard. Every
value has a documented default; a missing key never writes to the database.
"""

from __future__ import annotations

import os
from typing import TYPE_CHECKING, Any

if TYPE_CHECKING:
    from happyclaw.infra.db.repos.settings import SettingsRepo

TRUST_LEVELS = ("L0", "L1", "L2", "L3", "L4")
DEFAULT_TRUST_LEVEL = "L1"
KEY_PREFIX = "evolution."

POLICY_DEFAULTS: dict[str, Any] = {
    "trust_level": DEFAULT_TRUST_LEVEL,
    "auto_apply": False,
    "eval_on_apply": True,
    "mine_interval_s": 21600,
    "daily_issue_limit": 5,
    "daily_apply_limit": 2,
    "task_timeout_s": 900,
    "max_consecutive_failures": 3,
    "build_enabled": False,
    "canary_timeout_s": 120,
    "paused": False,
}

_BOOL_KEYS = frozenset({"auto_apply", "eval_on_apply", "build_enabled", "paused"})
_INT_KEYS = frozenset(
    {
        "mine_interval_s",
        "daily_issue_limit",
        "daily_apply_limit",
        "task_timeout_s",
        "max_consecutive_failures",
        "canary_timeout_s",
    }
)
_TRUTHY = frozenset({"1", "true", "yes", "on"})
_FALSY = frozenset({"0", "false", "no", "off"})


def _parse_bool(raw: Any, default: bool) -> bool:
    if isinstance(raw, bool):
        return raw
    text = str(raw or "").strip().lower()
    if text in _TRUTHY:
        return True
    if text in _FALSY:
        return False
    return default


def _parse_int(raw: Any, default: int, *, minimum: int = 0) -> int:
    try:
        value = int(str(raw).strip())
    except (TypeError, ValueError):
        return default
    return value if value >= minimum else default


def read_policy(settings: SettingsRepo | None) -> dict[str, Any]:
    """Return the effective policy, falling back to defaults per key."""
    policy = dict(POLICY_DEFAULTS)
    if settings is None:
        return policy
    for key, default in POLICY_DEFAULTS.items():
        raw = settings.get(f"{KEY_PREFIX}{key}")
        if raw is None:
            continue
        if key in _BOOL_KEYS:
            policy[key] = _parse_bool(raw, bool(default))
        elif key in _INT_KEYS:
            policy[key] = _parse_int(raw, int(default))
        elif key == "trust_level":
            text = str(raw).strip().upper()
            policy[key] = text if text in TRUST_LEVELS else default
    return policy


def write_policy(settings: SettingsRepo | None, values: dict[str, Any]) -> dict[str, Any]:
    """Persist the provided keys (ignoring unknown ones) and return the policy."""
    if settings is not None:
        for key, value in values.items():
            if key not in POLICY_DEFAULTS or value is None:
                continue
            if key == "trust_level":
                text = str(value).strip().upper()
                if text not in TRUST_LEVELS:
                    continue
                settings.set(f"{KEY_PREFIX}{key}", text)
            elif key in _BOOL_KEYS:
                settings.set(f"{KEY_PREFIX}{key}", "1" if bool(value) else "0")
            elif key in _INT_KEYS:
                settings.set(f"{KEY_PREFIX}{key}", str(max(int(value), 0)))
    return read_policy(settings)


def paused_by_env() -> bool:
    """Environment kill switch, checked in addition to the stored policy."""
    return _parse_bool(os.environ.get("HAPPYCLAW_EVOLUTION_PAUSED"), False)


def effective_level(
    policy: dict[str, Any],
    *,
    code_lab: bool,
    build: bool,
    canary: bool,
    trust_ok: bool,
) -> tuple[str, str | None]:
    """Return the highest level the current prerequisites actually allow.

    The requested level is a ceiling: a missing prerequisite downgrades one step
    at a time and reports the first blocking reason.
    """
    requested = str(policy.get("trust_level") or DEFAULT_TRUST_LEVEL).upper()
    if requested not in TRUST_LEVELS:
        requested = DEFAULT_TRUST_LEVEL
    if not trust_ok:
        return "L0", "trust_root_mismatch"
    if requested == "L0":
        return "L0", None
    if not bool(policy.get("eval_on_apply")):
        return "L0", "eval_disabled"
    if requested == "L1":
        return "L1", None
    if not code_lab:
        return "L1", "code_lab_disabled"
    if requested == "L2":
        return "L2", None
    if not build:
        return "L2", "build_disabled"
    if requested == "L3":
        return "L3", None
    if not canary:
        return "L3", "canary_unavailable"
    return "L4", None


__all__ = [
    "DEFAULT_TRUST_LEVEL",
    "KEY_PREFIX",
    "POLICY_DEFAULTS",
    "TRUST_LEVELS",
    "effective_level",
    "paused_by_env",
    "read_policy",
    "write_policy",
]
