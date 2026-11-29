"""Dashboard HITL resume mixin for GlobalProcessor."""

# mypy: disable-error-code="attr-defined"

from __future__ import annotations

import time
from collections.abc import AsyncIterator
from typing import Any

from happyclaw.infra.agents.teams import is_team_agent
from happyclaw.infra.agents.teams.team_manager import (
    stamp_team_host_chunk as _maybe_stamp_team_host,
)
from happyclaw.infra.gateway.hitl.coordinator import iter_with_session_auto_approve
from happyclaw.infra.gateway.process.usage_record import UsageTracker
from happyclaw.infra.history.projection import TurnHistoryTracker
from happyclaw.infra.utils.locale import resolve_user_locale
from happyclaw.infra.utils.turn_failure import log_failed_tool_results

from ._base import _ProcessorBase
from .helpers import _elapsed_ms, _stream_error


class HitlMixin(_ProcessorBase):
    async def iter_hitl_resume_chunks(
        self,
        *,
        agent_id: str,
        thread_id: str,
        user_id: int,
        decisions: list[dict[str, Any]],
    ) -> AsyncIterator[dict[str, Any]]:
        """Resume a dashboard HITL turn with the normal history bookkeeping."""
        usage_tracker = UsageTracker()
        history_tracker = TurnHistoryTracker.from_request({})
        turn_started = time.perf_counter()
        completed = False
        failure_saved = False
        traj_on = self._agent_trajectory_enabled(agent_id)
        team_host = is_team_agent(self._agent_manager.get_row(agent_id))
        saw_tool_call = False
        emitted_tool_error_ids: set[str] = set()
        try:
            async for chunk in iter_with_session_auto_approve(
                self._agent_manager.resume_hitl(
                    agent_id,
                    thread_id,
                    decisions,
                ),
                thread_id=thread_id,
                policies=self._hitl.session_policies,
                resume=lambda next_decisions: self._agent_manager.resume_hitl(
                    agent_id, thread_id, next_decisions
                ),
            ):
                usage_tracker.observe(chunk)
                history_tracker.observe(chunk)
                self._observe_trajectory(
                    agent_id=agent_id,
                    thread_id=thread_id,
                    chunk=chunk,
                    enabled=traj_on,
                )
                if chunk.get("type") == "tool_call_chunk":
                    saw_tool_call = True
                if chunk.get("type") == "tool_result":
                    log_failed_tool_results(
                        chunk,
                        agent_id=agent_id,
                        thread_id=thread_id,
                        seen=emitted_tool_error_ids,
                        live=saw_tool_call,
                    )
                yield _maybe_stamp_team_host(chunk, agent_id, team_host)
            completed = True
        except Exception as exc:
            await self._record_stream_error(
                user_id=user_id, agent_id=agent_id, thread_id=thread_id, exc=exc
            )
            locale = resolve_user_locale(
                user_repo=self._user_repo,
                user_id=user_id,
                channel_type="dashboard",
            )
            message, error_code = _stream_error(exc, locale)
            payload: dict[str, Any] = {"type": "error", "message": message}
            if error_code:
                payload["error_code"] = error_code
            history_tracker.observe(payload)
            await self._persist_incomplete_turn(thread_id, history_tracker, title_source=None)
            failure_saved = True
            yield _maybe_stamp_team_host(payload, agent_id, team_host)
        finally:
            self._finish_trajectory(thread_id=thread_id, usage=usage_tracker.usage, enabled=traj_on)
            if completed:
                history_tracker.note_turn_duration(_elapsed_ms(turn_started))
            if not failure_saved and not completed:
                await self._persist_incomplete_turn(thread_id, history_tracker, title_source=None)
            if completed:
                self._touch_thread_after_turn(thread_id, None)
                self._record_turn_usage(
                    agent_id=agent_id,
                    user_id=user_id,
                    thread_id=thread_id,
                    usage=usage_tracker.usage,
                )
                await self._record_turn_history(thread_id, history_tracker)
