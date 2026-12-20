"""Live runtime handle and readiness checks for ``AgentManager``.

Split out of ``manager.py``. These methods answer "is this agent running, and if
not, why" — the live ``HarnessAgent`` handle, the public error mapping, the
dispatchability guard, and onboarding state. Bodies are moved verbatim.

Mixed into :class:`~happyclaw.infra.agents.manager.AgentManager`; ``get_agent``,
``_unavailable_error`` and ``_require_live_agent`` already have abstract stubs on
:class:`AgentManagerBase`.
"""

from __future__ import annotations

import logging
from typing import TYPE_CHECKING

from happyclaw.infra.agents.manager_base import AgentManagerBase
from happyclaw.infra.db.repos.agents import AgentRow
from happyclaw.infra.errors import ErrorCode, HappyClawError

if TYPE_CHECKING:
    from happyclaw_harness import HarnessAgent

logger = logging.getLogger(__name__)


class AgentRuntimeMixin(AgentManagerBase):
    """Live harness handle + readiness for an agent id."""

    # ------------------------------------------------------------------
    # Bootstrap state — runtime handle + cached flag
    # ------------------------------------------------------------------

    def is_bootstrapped(self, agent_id: str) -> bool:
        """Whether onboarding has completed for a running agent."""
        from happyclaw.infra.agents.teams import is_team_agent  # noqa: PLC0415

        # Team hosts skip BOOTSTRAP.md; they are ready as soon as the row exists.
        if is_team_agent(self.get_row(agent_id)):
            return True
        try:
            agent = self.get_agent(agent_id)
        except HappyClawError:
            return False
        if self._bootstrap_known.get(agent_id) is True:
            return True
        try:
            known = agent.is_bootstrapped()
        except HappyClawError:
            return False
        except Exception:
            logger.warning(
                "bootstrap check failed for agent %s; assuming bootstrapped",
                agent_id,
                exc_info=True,
            )
            return True
        if known:
            self._bootstrap_known[agent_id] = True
        return known

    # ------------------------------------------------------------------
    # Runtime access — live HarnessAgent handle
    # ------------------------------------------------------------------

    def get_agent(self, agent_id: str) -> HarnessAgent:
        """Return the live HarnessAgent for agent_id (ULID).

        Raises:
            AGENT_NOT_FOUND — no such agent row
            AGENT_FAILED — agent exists but last start failed
            AGENT_NOT_RUNNING — agent exists but is not loaded in harness
        """
        if self._harness_manager is None:
            raise self._unavailable_error(agent_id)
        try:
            return self._harness_manager.get_agent(agent_id).agent
        except KeyError:
            raise self._unavailable_error(agent_id) from None

    def _unavailable_error(self, agent_id: str) -> HappyClawError:
        """Map a missing live harness handle to the right public error code."""
        row = self.get_row(agent_id)
        if row is None:
            return HappyClawError(ErrorCode.AGENT_NOT_FOUND, f"agent {agent_id!r} not found")
        state = (row.last_state or "").strip().lower()
        if state in ("failed", "error"):
            return HappyClawError(ErrorCode.AGENT_FAILED, f"agent {agent_id!r} failed to start")
        if state in ("created", "starting") and not self._has_usable_model(row):
            # First run with no provider: an actionable "add a model" hint beats
            # the generic "expert is not enabled" copy.
            return HappyClawError(
                ErrorCode.AGENT_NO_MODEL,
                f"agent {agent_id!r} has no model configured",
            )
        return HappyClawError(ErrorCode.AGENT_NOT_RUNNING, f"agent {agent_id!r} not running")

    def ensure_dispatchable(self, agent_id: str) -> None:
        """Fail before the harness registry raises ``KeyError``.

        ``happyclaw_harness`` indexes its registry directly when a turn is
        dispatched, so an agent that never started surfaces as
        ``KeyError: 'main'`` and the UI shows a raw model error. Callers check
        here before enqueueing a turn to convert that into the public
        ``AGENT_NO_MODEL`` / ``AGENT_NOT_RUNNING`` 409 with actionable copy.
        """
        self.get_agent(agent_id)

    def _require_live_agent(self, agent_id: str) -> None:
        """Last-moment guard inside ``stream`` / ``call`` / ``resume_hitl``."""
        self.ensure_dispatchable(agent_id)

    def _has_usable_model(self, row: AgentRow) -> bool:
        if self._harness_manager is not None and self._harness_manager.shared_factory is not None:
            return True
        return bool((row.default_model or "").strip())


__all__ = ["AgentRuntimeMixin"]
