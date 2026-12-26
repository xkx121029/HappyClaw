"""Path helpers for installed DSH compatibility bundles."""

from __future__ import annotations

from collections.abc import Iterator
from pathlib import Path

from happyclaw.infra.plugins.profile.market_source import MarketInstallSource
from happyclaw.infra.utils.paths import PathLayout


def market_root() -> Path:
    """Unified market install root holding ``dsh/<native>/`` slots."""
    return PathLayout.from_env().market_dir


def installed_dirs(root: str | Path | None = None) -> Iterator[Path]:
    """Yield the ``current`` slot directory of each installed DSH bundle."""
    base = Path(root) if root is not None else market_root()
    if not base.is_dir():
        return
    try:
        slots = MarketInstallSource(base).installed_slots()
    except Exception:
        return
    for slot in slots.values():
        if slot.kind.value == "dsh":
            yield slot.slot
