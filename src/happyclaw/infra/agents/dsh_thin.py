"""DSH coordinator thin wrappers on :class:`AgentManager`.

These methods are one-line forwards to ``self._dsh()``, the on-demand DSH
runtime coordinator. They stay as thin methods on the manager so existing
callers and tests can keep patching ``manager.dsh_llm_status`` without knowing
about the coordinator object underneath.
"""

from __future__ import annotations

import logging
from collections.abc import Sequence
from typing import TYPE_CHECKING, Any, cast

from happyclaw.infra.agents.manager_base import AgentManagerBase

if TYPE_CHECKING:
    from happyclaw.infra.agents.dsh_runtime import DshRuntime
    from happyclaw.infra.agents.manager import AgentManager

logger = logging.getLogger(__name__)


class AgentDshThinMixin(AgentManagerBase):
    """DSH (plugin runtime) thin forwards on the agent manager."""

    # ------------------------------------------------------------------
    # DSH transport override (set before boot(); optional)
    # ------------------------------------------------------------------

    def set_dsh_transport_factory(self, factory: Any | None) -> None:
        """Override the S8 DSH transport factory (set before boot(); optional)."""
        self._dsh().set_transport_factory(factory)

    # ------------------------------------------------------------------
    # DSH coordinator — created on demand for partially built managers
    # ------------------------------------------------------------------

    def _dsh(self) -> DshRuntime:
        """DSH coordinator, created on demand for partially built managers."""
        from happyclaw.infra.agents.dsh_runtime import attach_dsh_runtime  # noqa: PLC0415

        return attach_dsh_runtime(cast("AgentManager", self))

    # ------------------------------------------------------------------
    # DSH — prompt store, LLM wiring, status
    # ------------------------------------------------------------------

    def _dsh_prompt_store(self) -> Any:
        """Return the DSH session-cursor store, importing it on first use."""
        return self._dsh().prompt_store()

    def _install_dsh_llm(self) -> None:
        """Wire the S8 model adapter into the harness factory when enabled."""
        self._dsh().install_llm()

    def dsh_llm_status(self) -> dict[str, Any]:
        """Read-only snapshot of the S8 adapter wiring (which refs, why)."""
        return self._dsh().llm_status()

    # ------------------------------------------------------------------
    # DSH — S2 tool assembly
    # ------------------------------------------------------------------

    def register_dsh_tool_provider(self, plugin_id: str, provider: Any) -> None:
        """Register the tool body provider for one ``dsh:<native>`` plugin (S2)."""
        self._dsh().register_tool_provider(plugin_id, provider)

    def dsh_tools_status(self) -> dict[str, Any]:
        """Read-only view of the last S2 assembly: mounted tools + skip reasons."""
        return self._dsh().tools_status()

    def _dsh_sandbox_root(self, row: Any) -> Any:
        """Workspace the DSH sandbox confines calls to, or None if unresolvable.

        Stays on the manager (rather than the DSH coordinator) because callers
        and tests patch this hook to simulate an unresolvable workspace.
        """
        try:
            from happyclaw.infra.agents.memory.thread_cleanup import (  # noqa: I001, PLC0415
                workspace_for_agent_row,
            )

            return workspace_for_agent_row(row, paths=self._paths)
        except Exception as exc:  # noqa: BLE001 - tool assembly must not fail here
            logger.warning("DSH sandbox workspace unavailable: %s", exc)
            return None

    def _dsh_runtime_tools(self, sandbox_root: Any) -> dict[str, Any]:
        """S10 exec grants for this agent; empty unless the stage is on."""
        return self._dsh()._runtime_tools(sandbox_root)

    def _dsh_plugin_tools(self, row: Any, *, reserved: Sequence[Any]) -> list[Any]:
        """Assemble read-only DSH tools for one agent (called only when enabled)."""
        return self._dsh().plugin_tools(row, reserved=reserved)
