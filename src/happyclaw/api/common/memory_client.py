"""Backward-compatible import path for the per-agent memory client.

The implementation moved to :mod:`happyclaw.infra.agents.memory.client` so that
``infra`` collectors no longer import the API package.
"""

from __future__ import annotations

from happyclaw.infra.agents.memory.client import (
    _open_memory_for_agent,
    call_memory_rpc,
    invalidate_cached_memory,
    memory_db_path,
    memory_db_path_for_cfg,
    memory_namespace,
    require_agent_owner_row,
)

__all__ = [
    "_open_memory_for_agent",
    "call_memory_rpc",
    "invalidate_cached_memory",
    "memory_db_path",
    "memory_db_path_for_cfg",
    "memory_namespace",
    "require_agent_owner_row",
]
