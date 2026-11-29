"""Team delegate and IM approval mixin for GlobalProcessor."""

# mypy: disable-error-code="attr-defined"

from __future__ import annotations

import time
from collections.abc import AsyncIterator
from typing import Any

from happyclaw_gateway.models import InboundMessage, MessageEvent
from happyclaw_harness.slash import SlashCommand
from happyclaw_harness.teams.inbox import InboxMessage
from happyclaw_harness.teams.processor import ReplyEvent
from happyclaw_harness.teams.util import PeerCall, PeerSession

from happyclaw.infra.gateway.hitl.coordinator import HitlSlashOutcome
from happyclaw.infra.gateway.hitl.phrases import ApprovalUtterance
from happyclaw.infra.gateway.process.message_keys import session_metadata_from_message
from happyclaw.infra.gateway.process.usage_record import UsageTracker
from happyclaw.infra.history.projection import TurnHistoryTracker

from ._base import _ProcessorBase
from .helpers import _elapsed_ms


class ImMixin(_ProcessorBase):
    # -- TeamProcessor (delegates to TeamManager) ------------------------------

    async def prepare_peer_session(self, call: PeerCall) -> PeerSession | None:
        return await self.teams.prepare_peer_session(call)

    async def record_peer_turn(
        self,
        call: PeerCall,
        thread_id: str,
        result: dict[str, Any],
    ) -> None:
        await self.teams.record_peer_turn(call, thread_id, result)

    def compose_followup(
        self,
        msg: InboxMessage,
        *,
        result_text: str | None,
        error_text: str | None,
    ) -> str:
        return self.teams.compose_followup(msg, result_text=result_text, error_text=error_text)

    async def on_reply(self, event: ReplyEvent) -> None:
        await self.teams.on_reply(event)

    async def _relay_im_approval(
        self,
        msg: InboundMessage,
        *,
        agent_id: str,
        user_id: int,
        channel_type: str,
        session_key: str,
        locale: str,
        command: SlashCommand | None = None,
        utterance: ApprovalUtterance | None = None,
    ) -> AsyncIterator[MessageEvent]:
        """Run an IM approval and bookkeep the resumed turn."""
        usage_tracker = UsageTracker()
        slash_outcome = HitlSlashOutcome()
        turn_started = time.perf_counter()

        async def _finalize(
            thread_id: str, tracker: TurnHistoryTracker, *, completed: bool
        ) -> None:
            if completed:
                tracker.note_turn_duration(_elapsed_ms(turn_started))
            await self._complete_resumed_history(thread_id, tracker, completed=completed)

        ctx = self._slash_ctx(
            agent_id=agent_id,
            user_id=user_id,
            channel_type=channel_type,
            session_key=session_key,
            metadata=msg.metadata,
        )
        if command is not None:
            stream = self._hitl.iter_slash_resolution(
                command,
                ctx,
                agent_manager=self._agent_manager,
                locale=locale,
                usage_tracker=usage_tracker,
                outcome=slash_outcome,
                history_finalize=_finalize,
                member_hitl=self.teams.deliver_member_hitl,
            )
        else:
            assert utterance is not None
            stream = self._hitl.iter_utterance_resolution(
                utterance,
                ctx,
                agent_manager=self._agent_manager,
                locale=locale,
                usage_tracker=usage_tracker,
                outcome=slash_outcome,
                history_finalize=_finalize,
                member_hitl=self.teams.deliver_member_hitl,
            )
        async for ev in stream:
            yield ev
        if not slash_outcome.completed_turn:
            return
        thread_id = self._thread_registry.get_bound_thread_id(session_key)
        if thread_id is None:
            thread_id = await self._thread_registry.get_or_create_by_key(
                session_key=session_key,
                agent_id=agent_id,
                user_id=user_id,
                channel_type=channel_type,
                channel_channel_id=msg.channel_id or None,
                channel_metadata=session_metadata_from_message(msg),
            )
        if thread_id:
            self._touch_thread_after_turn(thread_id, msg.text)
            if usage_tracker.usage:
                self._record_turn_usage(
                    agent_id=agent_id,
                    user_id=user_id,
                    thread_id=thread_id,
                    usage=usage_tracker.usage,
                )
