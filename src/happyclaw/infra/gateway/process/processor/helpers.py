"""Module-level helpers and small value types shared by the processor mixins."""

from __future__ import annotations

import logging
import time
from dataclasses import dataclass
from typing import Any, NamedTuple

from happyclaw_gateway.models import (
    InboundMessage,
    MessageEvent,
    MessageEventType,
    TextContent,
)
from happyclaw_harness.slash import SlashSink
from langchain_core.messages import HumanMessage

from happyclaw.i18n.domains.stream import format_stream_error
from happyclaw.infra.errors import HappyClawError

# Same logger name as the pre-split single-module processor.
logger = logging.getLogger("happyclaw.infra.gateway.process.processor")


def _elapsed_ms(started: float) -> int:
    return max(0, int((time.perf_counter() - started) * 1000))


def _inbound_thread_id(msg: InboundMessage) -> str | None:
    """Dashboard turns stamp ``metadata.thread_id``; IM often omits it."""
    raw = (msg.metadata or {}).get("thread_id")
    if isinstance(raw, str) and raw.strip():
        return raw.strip()
    return None


def _stream_error(exc: Exception, locale: str) -> tuple[str, str | None]:
    if isinstance(exc, HappyClawError):
        return exc.localized_message(locale), exc.code.value
    return format_stream_error(exc, locale), None


def _overwrite_last_user_text(request: dict[str, Any], text: str) -> None:
    """Replace the latest user-turn body without rebuilding the harness request."""
    messages = request.get("messages")
    if not isinstance(messages, list) or not messages:
        return
    last = messages[-1]
    if isinstance(last, dict):
        last["content"] = text
        return
    extra = getattr(last, "additional_kwargs", None)
    kwargs = dict(extra) if isinstance(extra, dict) else {}
    kept_id = getattr(last, "id", None)
    messages[-1] = HumanMessage(
        content=text,
        additional_kwargs=kwargs,
        **({"id": kept_id} if isinstance(kept_id, str) and kept_id else {}),
    )


class _MessageEventSink(SlashSink):
    def __init__(self) -> None:
        self.events: list[MessageEvent] = []

    async def text(self, line: str) -> None:
        self.events.append(
            MessageEvent(type=MessageEventType.MESSAGE, content=[TextContent(text=line)])
        )

    async def complete(self) -> None:
        pass


@dataclass(frozen=True)
class _ResolvedModelRoute:
    model_ref: str | None
    automatic: bool


class _ResolvedTurnMcp(NamedTuple):
    """Harness names go to the model; shown names go on history chips."""

    harness: list[str]
    shown: list[str]


def _mcp_server_names(raw: Any) -> list[str] | None:
    if isinstance(raw, list):
        names = [str(item).strip() for item in raw if str(item).strip()]
        return names or None
    if isinstance(raw, dict):
        names = [str(key).strip() for key in raw if str(key).strip()]
        return names or None
    return None
