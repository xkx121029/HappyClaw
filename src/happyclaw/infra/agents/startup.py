"""Agent creation bootstrap and workspace seeding for :class:`AgentManager`.

Split out of ``manager.py`` as a verbatim move. These methods cover "what runs
*after* an agent row is created but before the harness is usable": deferred
runtime start, the persisted config payload, and copying bundled expert files
into the workspace. Bodies are moved verbatim; cross-mixin calls resolve
through the MRO and public signatures are unchanged.
"""

from __future__ import annotations

import asyncio
import logging
from typing import TYPE_CHECKING, Any

from happyclaw.infra.agents.manager_base import AgentManagerBase
from happyclaw.infra.agents.settings.profile import (
    overlay_skill_package_ids,
    parse_config_json,
)

if TYPE_CHECKING:
    from happyclaw.infra.db.repos.agents import AgentRow

logger = logging.getLogger(__name__)


class AgentStartupMixin(AgentManagerBase):
    """Create-time bootstrap, config payload and expert template seeding."""

    # ------------------------------------------------------------------
    # Internal — agent startup & workspace seeding
    # ------------------------------------------------------------------

    async def _complete_create_bootstrap(self, row: AgentRow) -> None:
        """Start harness runtime after create (expert files are already seeded on disk)."""
        try:
            fresh = self._repos.agent_repo.get(row.agent_id)
            if fresh is None:
                return
            agent = await self._start_agent(fresh, init_workspace=True)
            if agent is not None and fresh.template_name:
                reload = getattr(agent, "reload_subagents", None)
                if callable(reload):
                    await asyncio.to_thread(reload)
        except Exception:
            logger.exception("Deferred bootstrap failed for agent %s", row.agent_id)

    def _agent_config_dict(self, row: AgentRow) -> dict[str, Any]:
        cfg = parse_config_json(row.config_json)
        return overlay_skill_package_ids(cfg, row)

    async def _seed_expert_template(self, row: AgentRow, template_name: str) -> None:
        """Copy bundled expert files into the agent workspace before harness start."""
        if self._expert_catalog is None:
            logger.warning(
                "Agent %s: template_name=%r set but no expert_catalog configured; skipping",
                row.agent_id,
                template_name,
            )
            return

        expert = self._expert_catalog.get(template_name)
        if expert is None:
            logger.warning(
                "Agent %s: expert %r not found in catalog; skipping template copy",
                row.agent_id,
                template_name,
            )
            return

        from happyclaw.infra.agents.experts.catalog import (  # noqa: PLC0415
            MANIFEST_FILENAME,
            seed_expert_directory,
        )

        expert_dir = self._expert_catalog.expert_dir(template_name)
        if not expert.files and not (expert_dir / MANIFEST_FILENAME).is_file():
            return

        if self._spec_is_opensandbox(self._backend_spec_for_row(row)):
            if self._harness_manager is None:
                logger.info(
                    "Agent %s: skip expert template seed until runtime (ephemeral OpenSandbox)",
                    row.agent_id,
                )
                return
            try:
                workspace = self._harness_manager.get_agent(row.agent_id).agent.workspace
            except KeyError:
                logger.info(
                    "Agent %s: skip expert template seed until runtime (ephemeral OpenSandbox)",
                    row.agent_id,
                )
                return
        else:
            workspace = self._backend_workspace_for_row(row)
        try:
            count = await seed_expert_directory(
                expert_dir=expert_dir,
                workspace=workspace,
                seed_paths=expert.files,
            )
        except Exception as exc:
            logger.warning(
                "Agent %s: expert template %r seed failed: %s",
                row.agent_id,
                template_name,
                exc,
            )
            return
        logger.info(
            "Agent %s: seeded expert template %r (%d files)",
            row.agent_id,
            template_name,
            count,
        )
