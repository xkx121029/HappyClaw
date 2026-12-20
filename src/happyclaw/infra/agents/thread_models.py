"""Thread model overrides and fallback model selection for ``AgentManager``.

Split out of ``manager.py``. These methods answer "which model should this thread
use, and which model may an automatic route fall back to right now". Bodies are
moved verbatim.

Mixed into :class:`~happyclaw.infra.agents.manager.AgentManager`; the
``_resolve_configured_fallback_model_ref`` stub already lives on
:class:`AgentManagerBase`.
"""

from __future__ import annotations

from happyclaw.infra.agents.manager_base import AgentManagerBase


class AgentThreadModelMixin(AgentManagerBase):
    """Per-thread model overrides plus health-aware fallback selection."""

    # ------------------------------------------------------------------
    # Thread model overrides
    # ------------------------------------------------------------------

    def get_thread_model(self, agent_id: str, thread_id: str) -> str | None:
        if self._harness_manager is None:
            return None
        return self._harness_manager.get_thread_model(agent_id, thread_id)

    def set_thread_model(self, agent_id: str, thread_id: str, model: str) -> None:
        if self._harness_manager is not None:
            self._harness_manager.set_thread_model(agent_id, thread_id, model)

    def clear_thread_model(self, agent_id: str, thread_id: str) -> None:
        if self._harness_manager is not None:
            self._harness_manager.clear_thread_model(agent_id, thread_id)

    def _resolve_configured_fallback_model_ref(self) -> str | None:
        """Return the configured fallback without applying runtime health."""
        name, model_id = self._repos.settings_repo.get_active_model()
        if name and model_id:
            ref = f"{name}/{model_id}"
            if self._providers.is_model_ref_usable(ref):
                return ref
        return self._providers.resolve_first_model_ref()

    def resolve_fallback_model_ref(self) -> str | None:
        """Return the first healthy model for an automatic route."""
        configured = self._resolve_configured_fallback_model_ref()
        if configured and self._model_health.is_routable(configured):
            return configured
        for candidate in self._providers.list_auto_route_candidates(needs_multimodal=False):
            if self._model_health.is_routable(candidate.ref):
                return candidate.ref
        return None

    def is_auto_route_model_available(self, ref: str) -> bool:
        """Return whether a usable model can start an automatic route now."""
        return self._providers.is_model_ref_usable(ref) and self._model_health.is_routable(ref)


__all__ = ["AgentThreadModelMixin"]
