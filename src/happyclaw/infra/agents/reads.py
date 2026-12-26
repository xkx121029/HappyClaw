"""Row reads for ``AgentManager``: pure DB lookups, no harness required.

Split out of ``manager.py``. Every method here answers a question the API and the
runtime ask constantly (by id, by owner, by name, by referenced provider/backend)
and none of them touch a live agent handle. Bodies are moved verbatim.

Mixed into :class:`~happyclaw.infra.agents.manager.AgentManager`; ``get_row`` and
``find_agents_using_provider`` already have abstract stubs on
:class:`AgentManagerBase`.
"""

from __future__ import annotations

from happyclaw.infra.agents.manager_base import AgentManagerBase
from happyclaw.infra.db.repos.agents import AgentRow


class AgentReadsMixin(AgentManagerBase):
    """Lookups over the agent table (enabled rows only)."""

    def get_row(self, agent_id: str) -> AgentRow | None:
        """Look up an agent row by its public agent_id (ULID). Returns None if absent."""
        return self._repos.agent_repo.get(agent_id)

    def list_agents(self, user_id: int) -> list[AgentRow]:
        return self._repos.agent_repo.list_by_user(user_id, include_disabled=False)

    def list_rows(self) -> list[AgentRow]:
        """Return all enabled agent rows (all users), sorted by creation time."""
        return self._repos.agent_repo.list_all(include_disabled=False)

    def resolve_user_agent(self, user_id: int, query: str) -> AgentRow | None:
        """Match an agent owned by *user_id* by id suffix, full id, or name."""
        q = query.strip()
        if not q:
            return None
        rows = self.list_agents(user_id)
        ql = q.lower()
        for row in rows:
            if row.agent_id == q or row.agent_id.endswith(q):
                return row
        for row in rows:
            if row.name.lower() == ql:
                return row
        partial = [r for r in rows if ql in r.name.lower()]
        return partial[0] if len(partial) == 1 else None

    def find_agents_using_provider(self, provider_name: str) -> list[dict[str, str]]:
        """Return agents referencing *provider_name* in config or default_model."""
        return self._providers.find_agents_using_provider(
            agent_repo=self._repos.agent_repo,
            get_config=self.get_config,
            provider_name=provider_name,
        )

    def find_agents_using_storage_backend(self, backend_name: str) -> list[dict[str, str]]:
        """Return agents whose ``config.backend`` references a storage backend by name."""
        from happyclaw.infra.backend.resolver import (
            find_agents_using_storage_backend,  # noqa: PLC0415
        )

        return find_agents_using_storage_backend(
            agent_repo=self._repos.agent_repo,
            get_config=self.get_config,
            backend_name=backend_name,
        )
