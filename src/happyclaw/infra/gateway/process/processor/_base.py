"""Construction and shared state for the GlobalProcessor mixin composition."""

from __future__ import annotations

from types import SimpleNamespace
from typing import TYPE_CHECKING, Any

from happyclaw.infra.agents.teams.team_manager import TeamManager
from happyclaw.infra.gateway.hitl.coordinator import HitlChannelCoordinator

if TYPE_CHECKING:
    from happyclaw.infra.agents.manager import AgentManager
    from happyclaw.infra.db.repos.agents import AgentRepo
    from happyclaw.infra.db.repos.audit import AuditRepo
    from happyclaw.infra.db.repos.connectors import ConnectorRepo
    from happyclaw.infra.db.repos.users import UserRepo
    from happyclaw.infra.gateway.slash.dispatcher import SlashDispatcher
    from happyclaw.infra.gateway.threads import ThreadRegistry


class _ProcessorBase:
    """State shared by every GlobalProcessor mixin."""

    _agent_manager: AgentManager
    _thread_registry: ThreadRegistry
    _audit_repo: AuditRepo
    _agent_repo: AgentRepo
    _user_repo: UserRepo
    _connector_repo: ConnectorRepo
    _knowledge_services: SimpleNamespace | None
    _dispatcher: SlashDispatcher
    _usage_repo: Any | None
    _thread_message_repo: Any | None
    _gateway: Any | None
    _hitl: HitlChannelCoordinator
    _trajectory_service: Any | None
    _title_inflight: set[str]
    _pending_system_prompt: set[str]
    teams: TeamManager

    def __init__(
        self,
        *,
        agent_manager: AgentManager,
        thread_registry: ThreadRegistry,
        audit_repo: AuditRepo,
        agent_repo: AgentRepo,
        user_repo: UserRepo,
        connector_repo: ConnectorRepo,
        knowledge_repo: Any | None = None,
        settings_repo: Any | None = None,
        provider_repo: Any | None = None,
        dispatcher: SlashDispatcher,
        usage_repo: Any | None = None,
        thread_message_repo: Any | None = None,
        gateway: Any | None = None,
        hitl: HitlChannelCoordinator | None = None,
        trajectory_service: Any | None = None,
    ) -> None:
        self._agent_manager = agent_manager
        self._thread_registry = thread_registry
        self._audit_repo = audit_repo
        self._agent_repo = agent_repo
        self._user_repo = user_repo
        self._connector_repo = connector_repo
        self._knowledge_services = (
            SimpleNamespace(
                knowledge_repo=knowledge_repo,
                settings_repo=settings_repo,
                provider_repo=provider_repo,
            )
            if knowledge_repo is not None and settings_repo is not None
            else None
        )
        self._dispatcher = dispatcher
        self._usage_repo = usage_repo
        self._thread_message_repo = thread_message_repo
        self._gateway = gateway
        self._hitl = hitl or HitlChannelCoordinator(audit_repo=audit_repo)
        self._trajectory_service = trajectory_service
        self._title_inflight: set[str] = set()
        self._pending_system_prompt: set[str] = set()
        self.teams = TeamManager(
            agent_manager=agent_manager,
            thread_registry=thread_registry,
            user_repo=user_repo,
            thread_message_repo=thread_message_repo,
            gateway=gateway,
            hitl_coordinator=self._hitl,
        )

    @property
    def hitl_coordinator(self) -> HitlChannelCoordinator:
        return self._hitl

    def replace_thread_message_repo(self, repo: Any) -> None:
        """Rebind projection writes after a control-plane restore."""
        self._thread_message_repo = repo
        self.teams.replace_thread_message_repo(repo)
