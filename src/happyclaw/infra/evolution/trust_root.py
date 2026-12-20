"""Pin the files self-evolution must never change.

The gate, the regression thresholds, the promoter, the policy and the audit
repository are the brakes. If any of them changes, automatic application is
downgraded to L0 until a human re-pins the trust root.
"""

from __future__ import annotations

import hashlib
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

from happyclaw.infra.evolution.storage import JsonStore
from happyclaw.infra.evolution.targets import evolution_root
from happyclaw.infra.utils.paths import PathLayout

TRUST_ROOT: tuple[str, ...] = (
    "happyclaw/infra/evolution/gate.py",
    "happyclaw/infra/evolution/eval/compare.py",
    "happyclaw/infra/evolution/promote.py",
    "happyclaw/infra/evolution/merge.py",
    "happyclaw/infra/evolution/trust_root.py",
    "happyclaw/infra/evolution/policy.py",
    "happyclaw/api/deps.py",
    "happyclaw/infra/db/repos/audit.py",
)


def package_parent() -> Path:
    """``.../src`` in a checkout, ``.../site-packages`` when installed."""
    return Path(__file__).resolve().parents[2]


def _sha256(path: Path) -> str:
    try:
        return hashlib.sha256(path.read_bytes()).hexdigest()
    except OSError:
        return "missing"


def compute(root: Path | None = None) -> dict[str, str]:
    base = root or package_parent()
    return {relative: _sha256(base / relative) for relative in TRUST_ROOT}


def pin(
    paths: PathLayout,
    *,
    root: Path | None = None,
    clock: Callable[[], float] = time.time,
) -> dict[str, Any]:
    payload = {"files": compute(root), "pinned_at": int(clock())}
    JsonStore(evolution_root(paths)).write("trust_root.json", payload)
    return payload


def verify(
    paths: PathLayout, *, root: Path | None = None
) -> tuple[bool, list[str]]:
    """Return ``(ok, changed)``; an unpinned install is treated as trusted."""
    payload = JsonStore(evolution_root(paths)).read("trust_root.json")
    if not isinstance(payload, dict):
        return True, []
    pinned = payload.get("files")
    if not isinstance(pinned, dict) or not pinned:
        return True, []
    current = compute(root)
    changed = [
        relative
        for relative, digest in pinned.items()
        if current.get(str(relative)) != digest
    ]
    return (not changed), changed


__all__ = ["TRUST_ROOT", "compute", "package_parent", "pin", "verify"]
