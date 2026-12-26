"""Backend spec / backend workspace resolution for ``AgentManager``.

Split out of ``manager.py``: these six methods turn a persisted row into the
backend spec the harness is given (with the HappyClaw docker enrichments and the
Windows root neutralisation) and then into a :class:`BackendWorkspace` for
operations that run without a live agent (delete, memory path, seeding).

No behaviour change — the bodies are moved verbatim. Mixed into
:class:`~happyclaw.infra.agents.manager.AgentManager`; the abstract stubs for the
private helpers already live on :class:`AgentManagerBase`.
"""

from __future__ import annotations

from pathlib import Path
from typing import Any

from happyclaw.infra.agents.manager_base import AgentManagerBase
from happyclaw.infra.backend.docker_spec import (
    enrich_docker_backend_spec,
    inject_docker_global_environment,
)
from happyclaw.infra.backend.resolver import (
    default_agent_backend_spec,
    resolve_agent_backend_spec,
    windows_neutralize_host_root,
)
from happyclaw.infra.db.repos.agents import AgentRow
from happyclaw.infra.errors import ErrorCode, HappyClawError


class AgentBackendSpecMixin(AgentManagerBase):
    """Resolve the persisted backend of an agent into spec and workspace."""

    def _backend_spec_for_row(
        self,
        row: AgentRow,
        *,
        cfg: dict[str, Any] | None = None,
        workspace_dir: Path | None = None,
    ) -> Any:
        if cfg is None:
            cfg = self._agent_config_dict(row)
        backend_spec = cfg.get("backend")
        if workspace_dir is None:
            workspace_dir = self.resolve_workspace_dir(row.agent_id)
        if row.user_id is not None:
            from happyclaw.infra.users.resource_policy import (
                POLICY_WORKSPACE_ROOT_DIR,
                clamp_backend_to_workspace_root,
                effective_workspace_root_dir,
                persisted_workspace_within_root,
            )

            allowed = effective_workspace_root_dir(
                self._repos.user_policy_repo.get(row.user_id, POLICY_WORKSPACE_ROOT_DIR)
            )
            # Only rewrite a root the files already live under. Creating an
            # expert persists the snapped backend before the workspace exists;
            # startup must not jail a host workspace that was seeded earlier.
            if allowed and persisted_workspace_within_root(cfg, allowed):
                try:
                    backend_spec = clamp_backend_to_workspace_root(backend_spec, allowed)
                except ValueError as exc:
                    raise HappyClawError(ErrorCode.WORKSPACE_ROOT_RESTRICTED, str(exc)) from exc
        if backend_spec is None:
            return default_agent_backend_spec(workspace_dir)
        resolved = resolve_agent_backend_spec(
            backend_spec,
            repo=self._repos.storage_backend_repo,
        )
        # Windows: the dashboard defaults local backends to root_dir "/", and
        # older builds persisted the home drive ("C:/") even when HAPPYCLAW_HOME
        # lives elsewhere. Either root resolves to a different drive than the
        # workspace and breaks path checks.
        return windows_neutralize_host_root(
            resolved, workspace_dir=workspace_dir, agent_id=row.agent_id
        )

    def resolved_backend_spec(self, agent_id: str) -> Any:
        """Backend spec for *agent_id* with HappyClaw docker enrichments applied."""
        row = self._repos.agent_repo.get(agent_id)
        if row is None:
            return None
        return self._prepare_docker_backend(self._backend_spec_for_row(row), row)

    def _owner_username(self, row: AgentRow) -> str | None:
        if row.user_id is None:
            return None
        owner = self._repos.user_repo.get(row.user_id)
        if owner is None:
            return None
        return owner.username or None

    @staticmethod
    def _spec_is_opensandbox(spec: Any) -> bool:
        return isinstance(spec, dict) and str(spec.get("type") or "").lower() == "opensandbox"

    def _prepare_docker_backend(self, backend: Any, row: AgentRow) -> Any:
        """Inject HappyClaw docker defaults (prefix / agent_id / username) without overwrite."""
        if not isinstance(backend, dict) or backend.get("type") != "docker":
            return backend
        from happyclaw.infra.utils.env_file import env_file_path  # noqa: PLC0415

        enriched = enrich_docker_backend_spec(
            backend,
            agent_id=row.agent_id,
            username=self._owner_username(row),
        )
        return inject_docker_global_environment(enriched, env_file_path(self._paths.root))

    def _backend_workspace_for_row(
        self,
        row: AgentRow,
        *,
        cfg: dict[str, Any] | None = None,
        workspace_dir: Path | None = None,
        allow_ephemeral_remote: bool = False,
    ) -> Any:
        """Resolve :class:`BackendWorkspace` for *row* without a running harness agent."""
        from happyclaw_harness.backends.workspace import BackendWorkspace  # noqa: PLC0415

        from happyclaw.infra.agents.workspace.dir import (
            system_files_path_from_config,  # noqa: PLC0415
        )
        from happyclaw.infra.backend.opensandbox_deps import (
            ensure_opensandbox_deps,  # noqa: PLC0415
        )
        from happyclaw.infra.backend.resolve_backend import (
            resolve_happyclaw_backend,  # noqa: PLC0415
        )

        if cfg is None:
            cfg = self._agent_config_dict(row)
        if workspace_dir is None:
            workspace_dir = self.resolve_workspace_dir(row.agent_id)
        backend = self._prepare_docker_backend(
            self._backend_spec_for_row(row, cfg=cfg, workspace_dir=workspace_dir),
            row,
        )
        if self._spec_is_opensandbox(backend) and not allow_ephemeral_remote:
            # Stopped-agent / seed fallback: do not create a throwaway remote sandbox.
            backend = {
                "type": "filesystem",
                "root_dir": str(workspace_dir),
                "virtual_mode": True,
            }
        elif self._spec_is_opensandbox(backend):
            ensure_opensandbox_deps(allow_install=True)
        from happyclaw.infra.backend.compat import adapt_backend_protocol  # noqa: PLC0415

        return BackendWorkspace(
            adapt_backend_protocol(resolve_happyclaw_backend(backend, workspace_dir=workspace_dir)),
            workspace_dir,
            system_files_path=system_files_path_from_config(cfg),
        )
