"""GlobalProcessor — happyclaw-gateway MessageProcessor; team room lives on TeamManager."""

from __future__ import annotations

from happyclaw.infra.gateway.hitl.stream_compat import install_harness_hitl_compat

from ._base import _ProcessorBase
from .helpers import (
    _elapsed_ms,
    _inbound_thread_id,
    _mcp_server_names,
    _MessageEventSink,
    _overwrite_last_user_text,
    _ResolvedModelRoute,
    _ResolvedTurnMcp,
    _stream_error,
    logger,
)
from .history import HistoryMixin
from .hitl import HitlMixin
from .im import ImMixin
from .model import ModelMixin
from .request import RequestMixin
from .slash import SlashMixin
from .trajectory import TrajectoryMixin
from .turn import TurnMixin

install_harness_hitl_compat()


class GlobalProcessor(
    TurnMixin,
    HitlMixin,
    RequestMixin,
    HistoryMixin,
    ModelMixin,
    SlashMixin,
    ImMixin,
    TrajectoryMixin,
    _ProcessorBase,
):
    """Routes InboundMessages by ``tenant_id`` to the correct HarnessAgent."""


__all__ = [
    "GlobalProcessor",
    "_MessageEventSink",
    "_ResolvedModelRoute",
    "_ResolvedTurnMcp",
    "_elapsed_ms",
    "_inbound_thread_id",
    "_mcp_server_names",
    "_overwrite_last_user_text",
    "_stream_error",
    "logger",
]
