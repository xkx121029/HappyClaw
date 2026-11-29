"""Harness request construction mixin for GlobalProcessor."""

# mypy: disable-error-code="attr-defined"

from __future__ import annotations

from typing import Any

from happyclaw_gateway.models import InboundMessage

from happyclaw.infra.gateway.media.attachment_hints import (
    content_blocks_need_vision,
    inbound_attachments_from_parts,
)
from happyclaw.infra.gateway.process.agent_resolve import media_backend_for_agent
from happyclaw.infra.gateway.process.harness_request import (
    build_content_from_message,
    build_harness_request,
)
from happyclaw.infra.gateway.process.message_keys import INBOUND_ATTACHMENTS_KEY
from happyclaw.infra.knowledge.default_open import stamp_turn_knowledge_config
from happyclaw.infra.utils.locale import resolve_user_locale

from ._base import _ProcessorBase
from .helpers import _overwrite_last_user_text, _ResolvedTurnMcp, logger


class RequestMixin(_ProcessorBase):
    async def _build_dashboard_request(
        self,
        msg: InboundMessage,
        *,
        agent_id: str,
        user_id: int,
        session_key: str,
        thread_id: str,
        meta: dict[str, Any],
    ) -> dict[str, Any]:
        from happyclaw.infra.gateway.process.message_keys import COMPOSER_CTX_KEY  # noqa: PLC0415

        media_backend = media_backend_for_agent(self._agent_manager, agent_id)
        source = f"{msg.channel_type}/{msg.channel_id}"
        locale = resolve_user_locale(
            user_repo=self._user_repo,
            user_id=user_id,
            channel_type=msg.channel_type or "unknown",
            metadata=meta,
        )
        content = await build_content_from_message(
            msg,
            media_backend=media_backend,
            locale=locale,
        )
        model_route = self._resolve_harness_model_route(
            agent_id,
            thread_id,
            meta,
            user_id=user_id,
            needs_multimodal=content_blocks_need_vision(content),
        )
        model_ref = model_route.model_ref
        reasoning_overrides = self._resolve_reasoning_overrides(
            user_id=user_id,
            thread_id=thread_id,
            model_ref=model_ref,
            meta=meta,
        )

        message_kwargs: dict[str, Any] = {}
        composer = meta.get(COMPOSER_CTX_KEY)
        if isinstance(composer, dict) and composer:
            message_kwargs[COMPOSER_CTX_KEY] = composer
        attachments = meta.get(INBOUND_ATTACHMENTS_KEY)
        if not isinstance(attachments, list) or not attachments:
            attachments = inbound_attachments_from_parts(msg.content)
        if attachments:
            message_kwargs[INBOUND_ATTACHMENTS_KEY] = attachments

        explicit_mcp = meta.get("mcp_servers")
        # Dashboard always sends mcp_servers (possibly []); trust that list so
        # users can opt out of default_open for a turn. Missing key → IM-style defaults.
        if isinstance(explicit_mcp, list):
            apply_defaults = False
        else:
            explicit_mcp = None
            apply_defaults = True
        resolved_mcp = await self._resolve_turn_mcp_servers(
            agent_id=agent_id,
            user_id=user_id,
            explicit=explicit_mcp,
            apply_defaults=apply_defaults,
        )
        mcp_servers = resolved_mcp.harness if resolved_mcp is not None else None
        shown_mcp = resolved_mcp.shown if resolved_mcp is not None else None
        if mcp_servers:
            # History chips use the viewer's catalog names. The harness request
            # below keeps the names registered on the shared expert.
            shown = shown_mcp if shown_mcp is not None else mcp_servers
            if isinstance(composer, dict) and composer:
                stamped = dict(composer)
                stamped["connectors"] = list(shown)
                message_kwargs[COMPOSER_CTX_KEY] = stamped
            else:
                from happyclaw.infra.gateway.process.message_keys import (  # noqa: PLC0415
                    build_composer_context,
                )

                row = self._agent_repo.get(agent_id)
                default_model = (row.default_model if row is not None else None) or None
                built = build_composer_context(
                    mcp_servers=shown,
                    skills=meta.get("skills") if isinstance(meta.get("skills"), list) else None,
                    target_agent_ids=None,
                    model_ref=model_ref,
                    default_model=default_model,
                )
                if built:
                    message_kwargs[COMPOSER_CTX_KEY] = built

        client_message_id = meta.get("client_message_id")
        request = build_harness_request(
            thread_id=thread_id,
            user_id=user_id,
            agent_id=agent_id,
            session_key=session_key,
            source=source,
            content=content,
            model=model_ref,
            auto_route=model_route.automatic,
            message_kwargs=message_kwargs or None,
            reasoning_overrides=reasoning_overrides,
            message_id=client_message_id if isinstance(client_message_id, str) else None,
        )
        self.teams.stamp_host_runtime(request, agent_id)
        self._attach_turn_knowledge_config(
            request,
            user_id=user_id,
            is_admin=bool(meta.get("user_is_admin")),
            explicit_ids=meta.get("knowledge_base_ids")
            if isinstance(meta.get("knowledge_base_ids"), list)
            else None,
            locale=locale,
            agent_id=agent_id,
        )

        if mcp_servers:
            request["mcp_servers"] = mcp_servers
        if "skills" in meta:
            request["skills"] = meta["skills"]
        self._apply_turn_hitl_policy(thread_id, meta)
        return self._stamp_turn_conversation_mode(
            request,
            agent_id=agent_id,
            thread_id=thread_id,
            meta=meta,
            user_text=msg.text,
            mcp_servers=mcp_servers,
            locale=locale,
        )

    def _apply_turn_hitl_policy(self, thread_id: str, meta: dict[str, Any] | None) -> None:
        raw = (meta or {}).get("hitl_policy")
        if raw is None:
            return
        self._hitl.session_policies.set(thread_id, raw)

    def _sync_and_resolve_conversation_mode(
        self,
        agent_id: str,
        thread_id: str,
        *,
        meta: dict[str, Any] | None,
        user_text: str,
    ) -> tuple[Any, str | None]:
        from happyclaw.infra.agents.conversation_mode import (
            is_plan_execute_utterance,
            parse_conversation_mode,
            resolve_conversation_mode,
        )

        thread = self._thread_registry.get_thread(thread_id)
        thread_mode = thread.conversation_mode if thread is not None else None
        pending = (thread.pending_plan_path if thread is not None else None) or ""
        explicit = (meta or {}).get("conversation_mode")
        sticky = parse_conversation_mode(thread_mode)
        if pending and sticky == "plan" and is_plan_execute_utterance(user_text):
            self._thread_registry.update_composer(
                thread_id,
                conversation_mode="craft",
                pending_plan_path=None,
            )
            return "craft", pending
        mode = resolve_conversation_mode(
            explicit=explicit,
            thread_mode=thread_mode,
            default_mode=self._agent_manager.get_config(agent_id).get("conversation_mode"),
        )
        if isinstance(explicit, str) and explicit in ("ask", "plan", "craft"):
            self._thread_registry.update_composer(
                thread_id,
                conversation_mode=explicit,
            )
        return mode, None

    def _stamp_turn_conversation_mode(
        self,
        request: dict[str, Any],
        *,
        agent_id: str,
        thread_id: str,
        meta: dict[str, Any] | None,
        user_text: str,
        mcp_servers: list[str] | None,
        locale: str,
    ) -> dict[str, Any]:
        from happyclaw.infra.agents.conversation_mode import execute_user_message

        mode, execute_path = self._sync_and_resolve_conversation_mode(
            agent_id, thread_id, meta=meta, user_text=user_text
        )
        if execute_path:
            _overwrite_last_user_text(request, execute_user_message(execute_path, locale))
        self._attach_conversation_mode(request, mode)
        if mode in ("ask", "plan"):
            request.pop("mcp_servers", None)
            request["skills"] = []
        elif mcp_servers:
            request["mcp_servers"] = mcp_servers
        return request

    def _attach_conversation_mode(self, request: dict[str, Any], mode: Any) -> None:
        from happyclaw.infra.agents.conversation_mode import stamp_conversation_mode

        stamp_conversation_mode(request, mode)

    def _done_chunk(self, thread_id: str, *, duration_ms: int | None = None) -> dict[str, Any]:
        payload: dict[str, Any] = {"type": "done"}
        if duration_ms is not None and duration_ms >= 0:
            payload["duration_ms"] = duration_ms
        thread = self._thread_registry.get_thread(thread_id)
        if thread is None:
            return payload
        if thread.conversation_mode:
            payload["conversation_mode"] = thread.conversation_mode
        if thread.pending_plan_path:
            payload["pending_plan_path"] = thread.pending_plan_path
        return payload

    def _plan_ready_hint(self, thread_id: str, locale: str) -> str:
        from happyclaw.i18n import tr
        from happyclaw.infra.agents.conversation_mode import parse_conversation_mode

        thread = self._thread_registry.get_thread(thread_id)
        if thread is None:
            return ""
        if parse_conversation_mode(thread.conversation_mode) != "plan":
            return ""
        path = (thread.pending_plan_path or "").strip()
        if not path:
            return ""
        return tr("conversation_mode.plan_ready", locale, path=path)

    def _attach_turn_knowledge_config(
        self,
        request: dict[str, Any],
        *,
        user_id: int,
        is_admin: bool,
        explicit_ids: list[str] | None,
        locale: str,
        agent_id: str | None = None,
    ) -> None:
        """Expose selected knowledge-base ids for the search_knowledge tool."""
        if self._knowledge_services is None:
            return
        bases = (
            self._knowledge_services.knowledge_repo.list_all()
            if is_admin
            else self._knowledge_services.knowledge_repo.list_visible(user_id)
        )
        extra_ids = self._agent_manager.default_knowledge_base_ids(agent_id) if agent_id else None
        stamp_turn_knowledge_config(
            request,
            visible_bases=bases,
            explicit_ids=explicit_ids,
            owner_user_id=user_id,
            extra_ids=extra_ids,
            is_admin=is_admin,
            locale=locale,
        )

    async def _resolve_turn_mcp_servers(
        self,
        *,
        agent_id: str,
        user_id: int,
        explicit: list[str] | None,
        apply_defaults: bool | None = None,
        raise_on_failure: bool = True,
    ) -> _ResolvedTurnMcp | None:
        """Merge turn picks with default_open and ensure tools are loaded.

        Dashboard / HTTP paths should keep ``raise_on_failure=True`` so the
        client sees a clear MCP load error. IM ingress uses ``False`` so a
        flaky connector does not abort the whole message turn.
        """
        from happyclaw.infra.agents.teams import is_team_agent  # noqa: PLC0415
        from happyclaw.infra.errors import ErrorCode, HappyClawError  # noqa: PLC0415

        # Team hosts only dispatch — never attach MCP tools.
        row = self._agent_manager.get_row(agent_id)
        if is_team_agent(row):
            return None
        owner_raw = getattr(row, "user_id", None) if row is not None else None
        owner_id = owner_raw if isinstance(owner_raw, int) else None

        extra_defaults = self._agent_manager.default_mcp_servers(agent_id)
        merged = self._agent_manager.merge_turn_mcp_servers(
            user_id,
            explicit,
            apply_defaults=apply_defaults,
            extra_defaults=extra_defaults,
            agent_owner_id=owner_id,
        )
        if not merged:
            return None
        harness = list(merged)
        shown = list(merged)
        if owner_id is not None and owner_id != user_id:
            harness = self._agent_manager.align_mcp_names_to_harness(owner_id, user_id, merged)
            shown = self._agent_manager.mcp_names_for_chips(owner_id, user_id, merged, harness)
        failed = await self._agent_manager.prepare_chat_mcp(
            agent_id,
            merged,
            connector_user_id=user_id,
        )
        if failed:
            detail = f"mcp load failed: {', '.join(failed)}"
            if raise_on_failure:
                raise HappyClawError(ErrorCode.CONNECTOR_MCP_LOAD_FAILED, detail)
            logger.warning(
                "skipping turn MCP for agent=%s user=%s (%s)",
                agent_id,
                user_id,
                detail,
            )
            return None
        return _ResolvedTurnMcp(harness=harness, shown=shown)
