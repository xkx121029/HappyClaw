"""Slash context and approval-phrase mixin for GlobalProcessor."""

# mypy: disable-error-code="attr-defined"

from __future__ import annotations

from collections.abc import AsyncIterator
from typing import Any

from happyclaw_gateway.models import InboundMessage, MessageEvent

from happyclaw.infra.gateway.hitl.phrases import ApprovalUtterance, match_approval_utterance
from happyclaw.infra.gateway.slash.ctx import SlashCtx, build_slash_ctx

from ._base import _ProcessorBase


class SlashMixin(_ProcessorBase):
    def _slash_ctx(
        self,
        *,
        agent_id: str,
        user_id: int,
        channel_type: str,
        session_key: str,
        metadata: dict[str, Any] | None = None,
    ) -> SlashCtx:
        return build_slash_ctx(
            gateway=self._gateway,
            thread_registry=self._thread_registry,
            agent_repo=self._agent_repo,
            connector_repo=self._connector_repo,
            user_repo=self._user_repo,
            agent_manager=self._agent_manager,
            usage_repo=self._usage_repo,
            agent_id=agent_id,
            user_id=user_id,
            channel_type=channel_type,
            session_key=session_key,
            metadata=metadata,
            paths=self._agent_manager.paths,
            default_timezone=self._agent_manager.happyclaw_config.default_timezone,
        )

    def _phrase_to_apply(
        self,
        text: str | None,
        *,
        session_key: str,
        agent_id: str,
        user_id: int,
    ) -> ApprovalUtterance | None:
        """Whole-message approval reply, or a reset while a bypass is active."""
        utterance = match_approval_utterance(text)
        if utterance is None:
            return None
        pending = self._hitl.owned_tool_approval(
            session_key,
            agent_id=agent_id,
            user_id=user_id,
        )
        if utterance.kind == "reset":
            if pending is not None:
                return utterance
            bound = self._thread_registry.get_bound_thread_id(session_key)
            if not isinstance(bound, str) or not bound.strip():
                return None
            if self._hitl.session_policies.get(bound).mode == "ask":
                return None
            return utterance
        if pending is None:
            return None
        return utterance

    def _reset_thread_ids(
        self,
        *,
        session_key: str,
        agent_id: str,
        user_id: int,
    ) -> tuple[list[str], bool]:
        record = self._hitl.owned_tool_approval(
            session_key,
            agent_id=agent_id,
            user_id=user_id,
        )
        thread_ids: list[str] = []
        if record is not None:
            for thread_id in (record.thread_id, record.resume_thread_id):
                if isinstance(thread_id, str) and thread_id.strip() and thread_id not in thread_ids:
                    thread_ids.append(thread_id.strip())
        bound = self._thread_registry.get_bound_thread_id(session_key)
        if isinstance(bound, str) and bound.strip() and bound not in thread_ids:
            thread_ids.append(bound.strip())
        return thread_ids, record is not None

    async def _iter_applied_phrase(
        self,
        msg: InboundMessage,
        *,
        phrase: ApprovalUtterance,
        agent_id: str,
        user_id: int,
        channel_type: str,
        session_key: str,
        locale: str,
    ) -> AsyncIterator[MessageEvent]:
        if phrase.kind == "reset":
            thread_ids, pending = self._reset_thread_ids(
                session_key=session_key,
                agent_id=agent_id,
                user_id=user_id,
            )
            self._hitl.clear_bypass(thread_ids)
            async for ev in self._hitl.iter_reset_notice(locale=locale, pending=pending):
                yield ev
            return
        async for ev in self._relay_im_approval(
            msg,
            agent_id=agent_id,
            user_id=user_id,
            channel_type=channel_type,
            session_key=session_key,
            locale=locale,
            utterance=phrase,
        ):
            yield ev
