"""Turn dispatch, streaming and HITL resume for :class:`AgentManager`.

Split out of :mod:`happyclaw.infra.agents.manager` as a verbatim move so that
module keeps lifecycle, runtime state and request preparation. Cross-mixin
calls are declared as stubs on :class:`AgentManagerBase` and resolved through
the MRO; public signatures are unchanged.
"""

from __future__ import annotations

import asyncio
from collections.abc import AsyncIterator
from contextlib import suppress
from typing import Any, cast

from happyclaw.infra.agents.manager_base import AgentManagerBase
from happyclaw.infra.agents.pool import _norm_path
from happyclaw.infra.agents.security.hitl_session import (
    hitl_thread_scope,
    thread_id_from_request,
)
from happyclaw.infra.agents.settings.runtime_limits import (
    apply_agent_runtime_to_stream_request,
)
from happyclaw.infra.dsh.switches import skills_prompts_enabled as dsh_skills_prompts_enabled
from happyclaw.infra.utils.turn_failure import turn_model_scope


class AgentDispatchMixin(AgentManagerBase):
    """The turn entry points chat and the gateway dispatch through."""

    def _thread_execution_lock(self, agent_id: str, thread_id: str) -> asyncio.Lock:
        key = (agent_id, thread_id)
        lock = self._thread_execution_locks.get(key)
        if lock is None:
            lock = asyncio.Lock()
            self._thread_execution_locks[key] = lock
        return lock

    def _prepare_stream_request(self, agent_id: str, request: dict[str, Any]) -> dict[str, Any]:
        from happyclaw_harness.plugins import collect_plugin_tool_configs  # noqa: PLC0415

        req = dict(request)
        if req.get("agent_id") is None:
            req["agent_id"] = agent_id
        agent_cfg = self.get_config(agent_id)
        plugins_cfg = agent_cfg.get("plugins")
        tool_configs = collect_plugin_tool_configs(
            plugins_cfg if isinstance(plugins_cfg, dict) else None
        )
        if tool_configs:
            configurable = dict(req.get("configurable") or {})
            configurable["plugin_tool_configs"] = tool_configs
            req["configurable"] = configurable
        req = apply_agent_runtime_to_stream_request(req, agent_cfg)
        if dsh_skills_prompts_enabled():
            req = self._apply_dsh_skill_delta(agent_id, req)
        return req

    def _apply_dsh_skill_delta(self, agent_id: str, req: dict[str, Any]) -> dict[str, Any]:
        """Attach this turn's incremental DSH skill text, if the set changed.

        Pure bookkeeping over the per-agent snapshot cached at graph build time:
        no filesystem read happens per turn.
        """

        thread_id = str(req.get("thread_id") or "")
        text = self._dsh().advance_prompt(agent_id, thread_id)
        if not text:
            return req
        configurable = dict(req.get("configurable") or {})
        configurable["dsh_skills_delta"] = text
        req["configurable"] = configurable
        return req

    def _stream_model_label(self, agent_id: str, request: dict[str, Any], thread_id: str) -> str:
        raw = request.get("model")
        if isinstance(raw, str) and raw.strip():
            return raw.strip()
        cfg = request.get("configurable")
        if isinstance(cfg, dict):
            nested = cfg.get("model")
            if isinstance(nested, str) and nested.strip():
                return nested.strip()
        if thread_id:
            with suppress(Exception):
                override = self.get_thread_model(agent_id, thread_id)
                if override:
                    return override
        with suppress(Exception):
            row = self.get_row(agent_id)
            if row is not None and (row.default_model or "").strip():
                return str(row.default_model).strip()
        return ""

    async def stream(self, agent_id: str, request: dict[str, Any]) -> AsyncIterator[Any]:
        """Stream harness chunks (Langfuse tracing handled inside happyclaw-harness)."""
        if self._harness_manager is None:
            raise self._unavailable_error(agent_id)
        self._require_live_agent(agent_id)

        thread_id = str(request.get("thread_id") or "")
        dispatch_id = await self._dispatch_agent_id(agent_id, thread_id)
        async with (
            self._thread_execution_lock(agent_id, thread_id),
            self._track_invocation(agent_id),
        ):
            self._apply_pending_bootstrap_graph_refresh(dispatch_id)
            req = self._prepare_stream_request(agent_id, request)
            with (
                hitl_thread_scope(thread_id_from_request(req)),
                turn_model_scope(self._stream_model_label(agent_id, req, thread_id)),
            ):
                try:
                    async for chunk in self._harness_manager.stream(dispatch_id, cast(Any, req)):
                        yield chunk
                finally:
                    await self._finalize_session_workspace(agent_id, thread_id)
            self._apply_pending_bootstrap_graph_refresh(dispatch_id)

    async def call(self, agent_id: str, request: dict[str, Any]) -> dict[str, Any]:
        """Non-streaming harness invocation (one-shot agent call)."""
        if self._harness_manager is None:
            raise self._unavailable_error(agent_id)
        self._require_live_agent(agent_id)
        dispatch_id = await self._dispatch_agent_id(agent_id, str(request.get("thread_id") or ""))
        async with self._track_invocation(agent_id):
            self._apply_pending_bootstrap_graph_refresh(dispatch_id)
            req = self._prepare_stream_request(agent_id, request)
            thread_id = str(req.get("thread_id") or thread_id_from_request(req) or "")
            with (
                hitl_thread_scope(thread_id_from_request(req)),
                turn_model_scope(self._stream_model_label(agent_id, req, thread_id)),
            ):
                try:
                    result = await self._harness_manager.call(dispatch_id, cast(Any, req))
                finally:
                    await self._finalize_session_workspace(agent_id, thread_id)
            self._apply_pending_bootstrap_graph_refresh(dispatch_id)
        if not isinstance(result, dict):
            return {"result": result}
        return result

    async def resume_hitl(
        self,
        agent_id: str,
        thread_id: str,
        decisions: list[dict[str, Any]],
    ) -> AsyncIterator[Any]:
        """Resume a paused HITL interrupt for *thread_id*."""
        if self._harness_manager is None:
            raise self._unavailable_error(agent_id)
        self._require_live_agent(agent_id)
        dispatch_id = await self._dispatch_agent_id(agent_id, thread_id)
        async with (
            self._thread_execution_lock(agent_id, thread_id),
            self._track_invocation(agent_id),
        ):
            self._apply_pending_bootstrap_graph_refresh(dispatch_id)
            with (
                hitl_thread_scope(thread_id),
                turn_model_scope(self._stream_model_label(agent_id, {}, thread_id)),
            ):
                try:
                    async for chunk in self._harness_manager.resume_hitl(
                        dispatch_id, thread_id, decisions
                    ):
                        yield chunk
                finally:
                    await self._finalize_session_workspace(agent_id, thread_id)
            self._apply_pending_bootstrap_graph_refresh(dispatch_id)

    def cancel_stream(self, agent_id: str, thread_id: str) -> None:
        """Signal happyclaw-harness to stop the active stream for *(agent_id, thread_id)*."""
        if self._harness_manager is not None:
            dispatch_id = agent_id
            workspace = self.thread_workspace_path(agent_id, thread_id)
            if workspace is not None:
                dispatch_id = self._workspace_pool.get(agent_id, {}).get(
                    _norm_path(workspace), agent_id
                )
            self._harness_manager.cancel(dispatch_id, thread_id)


__all__ = ["AgentDispatchMixin"]
