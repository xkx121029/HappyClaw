"""Per-agent workspace resolution and persisted harness config.

Split out of ``manager.py`` (which keeps everything else) because these five
methods are the single source of truth for two questions the rest of the manager
asks over and over: *where* an agent's files live (host path or backend
workspace) and *what* its harness config looks like after overlaying the row
columns. No behaviour change — the bodies are moved verbatim.

Mixed into :class:`~happyclaw.infra.agents.manager.AgentManager`.
"""

from __future__ import annotations

import logging
from pathlib import Path
from typing import Any

from happyclaw.infra.agents.manager_base import AgentManagerBase
from happyclaw.infra.agents.pool import _norm_path
from happyclaw.infra.agents.settings.profile import dumps_config, extract_profile_from_config

logger = logging.getLogger(__name__)


class AgentWorkspaceConfigMixin(AgentManagerBase):
    """Agent workspace handles plus the harness config persisted for them."""

    def workspace_for_agent(self, agent_id: str) -> Any | None:
        """Return the agent's :class:`BackendWorkspace`.

        Reuses the live harness agent's workspace when the agent is running;
        only falls back to building a fresh backend from the row's spec when
        no live handle exists (agent stopped, failed, or harness not booted).
        """
        row = self.get_row(agent_id)
        if row is None:
            return None
        if self._harness_manager is not None:
            try:
                return self._harness_manager.get_agent(agent_id).agent.workspace
            except KeyError:
                pass
        return self._backend_workspace_for_row(row)

    def workspace_for_thread(self, agent_id: str, thread_id: str) -> Any | None:
        """Backend workspace for a conversation, falling back to the expert's."""
        path = self.thread_workspace_path(agent_id, thread_id)
        if path is None:
            return self.workspace_for_agent(agent_id)
        if self._harness_manager is not None:
            pooled = self._workspace_pool.get(agent_id, {}).get(_norm_path(path))
            if pooled:
                try:
                    return self._harness_manager.get_agent(pooled).agent.workspace
                except KeyError:
                    pass
        row = self.get_row(agent_id)
        if row is None:
            return None
        return self._backend_workspace_for_row(row, workspace_dir=path)

    def get_config(self, agent_id: str) -> dict[str, Any]:
        """Return harness config for agent_id, overlaying column skill_package_ids."""
        row = self._repos.agent_repo.get(agent_id)
        if row is None:
            return {}
        return self._agent_config_dict(row)

    def persist_harness_config(self, agent_id: str, cfg: dict[str, Any], **extra: Any) -> None:
        """Write harness keys to ``config_json`` and lift leftover profile fields.

        ``dumps_config`` strips profile keys (including ``skill_package_ids``). If those
        still only live in the dict, copy them onto empty columns so a later overlay
        does not drop mounts.
        """
        cfg = self._preserve_internal_layout(agent_id, cfg)
        lifted = extract_profile_from_config(cfg)
        row = self._repos.agent_repo.get(agent_id)
        kwargs: dict[str, Any] = {"config_json": dumps_config(cfg)}
        if row is not None:
            for key, value in lifted.items():
                current = getattr(row, key, None)
                if current is None or (isinstance(current, str) and not str(current).strip()):
                    kwargs[key] = value
        kwargs.update(extra)
        self._repos.agent_repo.update_config(agent_id, **kwargs)

    def resolve_workspace_dir(self, agent_id: str, *, persist_if_missing: bool = True) -> Path:
        """On-disk workspace for HappyClaw host FS ops (delete, memory path, …).

        May map agent-facing ``/.happyclaw/workspaces/…`` onto scoped ``root_dir``.
        ``_build_harness_config`` parses the persisted string directly from
        config — do not route harness through this host join.
        """
        from happyclaw.infra.agents.workspace.dir import (  # noqa: PLC0415
            neutralize_unwritable_local_root,
            resolve_workspace_host_path,
            workspace_dir_from_config,
        )

        cfg = self.get_config(agent_id)
        raw = cfg.get("workspace_dir")
        if isinstance(raw, str) and raw.strip():
            out = workspace_dir_from_config(cfg, paths=self._paths, agent_id=agent_id)
            try:
                intended = resolve_workspace_host_path(raw, cfg)
            except ValueError:
                intended = out
            if persist_if_missing and out.resolve() != intended.resolve():
                logger.warning(
                    "Agent %s: workspace %s is not writable; remapping to %s",
                    agent_id,
                    intended,
                    out,
                )
                new_cfg = neutralize_unwritable_local_root(dict(cfg))
                new_cfg["workspace_dir"] = str(out.resolve())
                if self._repos.agent_repo.get(agent_id) is not None:
                    self.persist_harness_config(agent_id, new_cfg)
            return out

        # Legacy / incomplete row: classic HappyClaw layout only (not scoped create default).
        out = self._paths.ensure_agent_workspace(agent_id)
        if persist_if_missing and self._repos.agent_repo.get(agent_id) is not None:
            new_cfg = dict(cfg)
            new_cfg["workspace_dir"] = str(out.resolve())
            self.persist_harness_config(agent_id, new_cfg)
        return out
