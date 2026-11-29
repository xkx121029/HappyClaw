"""HappyClaw↔HappyClaw instance bridge — remote agents, HTTP tunnel, chat relay.

Exports are resolved lazily via PEP 562.  Historically this package eagerly
imported :class:`BridgeManager`, which drags the agent/db/connector import tree
(~1.5k modules) into ``import happyclaw.launch`` merely to read a WebSocket
size constant.  Pre-listen boot paid that cost before the socket was bound.

Importing ``happyclaw.infra.bridge`` (or any other submodule, e.g.
``bridge.transport``) now stays cheap, while every public name below still
resolves on attribute access.
"""

from __future__ import annotations

from importlib import import_module
from typing import Any

_SYMBOL_TO_MODULE: dict[str, str] = {
    "BRIDGE_AGENT_PREFIX": "ids",
    "BridgeAgentRef": "ids",
    "format_bridge_agent_id": "ids",
    "parse_bridge_agent_id": "ids",
    "BridgeManager": "manager",
}

__all__ = list(_SYMBOL_TO_MODULE)


def __getattr__(name: str) -> Any:
    module_name = _SYMBOL_TO_MODULE.get(name)
    if module_name is None:
        raise AttributeError(f"module {__name__!r} has no attribute {name!r}")
    module = import_module(f"{__name__}.{module_name}")
    value = getattr(module, name)
    globals()[name] = value  # cache so subsequent access is a plain dict hit
    return value


def __dir__() -> list[str]:
    return sorted(set(globals()) | set(__all__))
