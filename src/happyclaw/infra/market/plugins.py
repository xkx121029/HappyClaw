"""Plugin records published on the HappyClaw portal."""

from __future__ import annotations

from typing import Any

from happyclaw.infra.market.normalize import valid_id
from happyclaw.infra.market.source import cached


def list_market_plugins() -> list[dict[str, Any]]:
    """Return portal plugin records, newest release of each id."""
    return cached("plugins")


def get_market_plugin(plugin_id: str) -> dict[str, Any] | None:
    if not valid_id(plugin_id):
        return None
    for item in cached("plugins"):
        if item.get("id") == plugin_id:
            return item
    return None
