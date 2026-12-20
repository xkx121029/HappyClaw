"""Invocation tracking shared by :class:`~happyclaw.infra.agents.manager.AgentManager`."""

from __future__ import annotations

import asyncio
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager

from happyclaw.infra.agents.manager_base import AgentManagerBase


class AgentInvocationMixin(AgentManagerBase):
    """Counts user-visible invocations and arbitrates history backfills.

    Mixin of :class:`AgentManager`; state is declared in ``AgentManagerBase``.
    """

    def is_agent_active(self, agent_id: str) -> bool:
        """Whether the agent is currently executing a user-visible invocation."""
        return self._active_invocations.get(agent_id, 0) > 0

    def try_begin_history_backfill(self, agent_id: str) -> bool:
        """Reserve an idle agent for one history backfill without racing a new turn."""
        if (
            self.is_agent_active(agent_id)
            or self._invocation_waiters.get(agent_id, 0) > 0
            or agent_id in self._history_backfills
        ):
            return False
        self._history_backfills[agent_id] = asyncio.Event()
        return True

    def end_history_backfill(self, agent_id: str) -> None:
        """Release one history-backfill reservation and wake waiting invocations."""
        event = self._history_backfills.pop(agent_id, None)
        if event is not None:
            event.set()

    async def _begin_invocation(self, agent_id: str) -> None:
        self._invocation_waiters[agent_id] = self._invocation_waiters.get(agent_id, 0) + 1
        try:
            while True:
                event = self._history_backfills.get(agent_id) or self._reclaim_holds.get(agent_id)
                if event is None:
                    break
                await event.wait()
        finally:
            waiting = self._invocation_waiters.get(agent_id, 1) - 1
            if waiting > 0:
                self._invocation_waiters[agent_id] = waiting
            else:
                self._invocation_waiters.pop(agent_id, None)
        self._active_invocations[agent_id] = self._active_invocations.get(agent_id, 0) + 1

    def _end_invocation(self, agent_id: str) -> None:
        active = self._active_invocations.get(agent_id, 1) - 1
        if active > 0:
            self._active_invocations[agent_id] = active
        else:
            self._active_invocations.pop(agent_id, None)
            if agent_id in self._reclaim_pending:
                self._ensure_reclaim_task()

    @asynccontextmanager
    async def _track_invocation(self, agent_id: str) -> AsyncIterator[None]:
        await self._begin_invocation(agent_id)
        try:
            yield
        finally:
            self._end_invocation(agent_id)


__all__ = ["AgentInvocationMixin"]
