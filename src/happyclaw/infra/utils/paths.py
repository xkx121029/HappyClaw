"""Filesystem layout for ``~/.happyclaw/``."""

from __future__ import annotations

import os
from dataclasses import dataclass
from pathlib import Path


def is_single_path_segment(name: str) -> bool:
    """True when *name* cannot escape a parent directory on any platform."""
    if not name or name in {".", ".."}:
        return False
    return "/" not in name and "\\" not in name and "\x00" not in name


def _migrated_default_home() -> Path:
    """Prefer ``~/.happyclaw``; auto-convert an existing ``~/.happyclaw`` install."""
    new_home = Path.home() / ".happyclaw"
    legacy_home = Path.home() / ".happyclaw"
    if not new_home.exists() and legacy_home.is_dir():
        try:
            legacy_home.rename(new_home)
        except OSError:
            return legacy_home
    return new_home


def _migrate_legacy_file(new_path: Path, legacy_name: str) -> Path:
    """Move one pre-rename file into place, falling back to it when the move fails."""
    legacy = new_path.with_name(legacy_name)
    if not new_path.exists() and legacy.exists():
        try:
            legacy.rename(new_path)
        except OSError:
            return legacy
    return new_path


def _migrated_db_path(new_db: Path) -> Path:
    """Prefer ``happyclaw.db``; auto-convert a legacy ``happyclaw.db``."""
    return _migrate_legacy_file(new_db, "happyclaw.db")


@dataclass(frozen=True)
class PathLayout:
    root: Path

    @classmethod
    def from_env(cls) -> PathLayout:
        """Resolve install root from ``HAPPYCLAW_HOME`` or ``~/.happyclaw``."""
        raw = os.environ.get("HAPPYCLAW_HOME", "").strip() or os.environ.get("HAPPYCLAW_HOME", "").strip()
        if raw:
            return cls(Path(raw).expanduser())
        return cls(_migrated_default_home())

    @property
    def wizard_password_file(self) -> Path:
        """Initial wizard password file: ``~/.happyclaw/happyclaw-login.txt`` (or ``$HAPPYCLAW_HOME/happyclaw-login.txt``)."""
        return _migrate_legacy_file(self.root / "happyclaw-login.txt", "happyclaw-login.txt")

    @property
    def db(self) -> Path:
        return _migrated_db_path(self.root / "happyclaw.db")

    @property
    def logs_dir(self) -> Path:
        """Structured runtime logs: ``~/.happyclaw/logs/``."""
        return self.root / "logs"

    @property
    def log(self) -> Path:
        return self.logs_dir / "happyclaw.log"

    def ensure_logs_dir(self) -> Path:
        """Create the logs directory and return it."""
        out = self.logs_dir
        out.mkdir(parents=True, exist_ok=True)
        return out

    def ensure_log(self) -> Path:
        """Create the logs directory and return ``happyclaw.log``."""
        self.ensure_logs_dir()
        return self.log

    @property
    def config(self) -> Path:
        return self.root / "config.json"

    @property
    def users_dir(self) -> Path:
        return self.root / "users"

    def user_dir(self, username: str) -> Path:
        return self.users_dir / username

    @property
    def agents_dir(self) -> Path:
        """Global agents directory: ~/.happyclaw/agents/"""
        return self.root / "agents"

    @property
    def expert_market_dir(self) -> Path:
        """Cached SkillHub expert templates: ``~/.happyclaw/expert_market/``."""
        return self.root / "expert_market"

    @property
    def published_experts_dir(self) -> Path:
        """User-published expert snapshots: ``~/.happyclaw/published_experts/``."""
        return self.root / "published_experts"

    @property
    def skill_packages_dir(self) -> Path:
        """Global skill package content: ``~/.happyclaw/skill-packages/``."""
        return self.root / "skill-packages"

    @property
    def knowledge_dir(self) -> Path:
        """Global knowledge base files: ``~/.happyclaw/knowledge/``."""
        return self.root / "knowledge"

    def agent_workspace(self, agent_id: str) -> Path:
        """Global agent workspace: ~/.happyclaw/agents/<agent_id>/"""
        return self.agents_dir / agent_id

    @property
    def projects_dir(self) -> Path:
        """Project roots created by HappyClaw: ``~/.happyclaw/projects/``."""
        return self.root / "projects"

    def project_root(self, project_id: str) -> Path:
        return self.projects_dir / project_id

    @property
    def sessions_dir(self) -> Path:
        """Per-conversation roots for threads without a project."""
        return self.root / "sessions"

    def session_root(self, thread_id: str) -> Path:
        return self.sessions_dir / thread_id

    def ensure_agent_workspace(self, agent_id: str) -> Path:
        """Global agent workspace, mkdir -p."""
        out = self.agent_workspace(agent_id)
        out.mkdir(parents=True, exist_ok=True)
        return out

    def ensure_root(self) -> Path:
        self.root.mkdir(parents=True, exist_ok=True)
        return self.root

    @property
    def plugins_dir(self) -> Path:
        return self.root / "plugins"

    @property
    def market_dir(self) -> Path:
        """Unified market install root: ``~/.happyclaw/market/``.

        HappyClaw portal installs keep their flat ``~/.happyclaw/plugins/<id>`` layout;
        this root only holds catalog installs (``market/dsh/<native>/``).
        """
        return self.root / "market"

    @property
    def tool_guard_rules_dir(self) -> Path:
        """User-editable command guard rules: ``~/.happyclaw/security/tool_guard/``."""
        return self.root / "security" / "tool_guard"

    @property
    def tool_guard_rules_file(self) -> Path:
        return self.tool_guard_rules_dir / "dangerous_shell_commands.yaml"

    @property
    def backups_dir(self) -> Path:
        """Stored system backup archives: ``~/.happyclaw/backups/``."""
        return self.root / "backups"

    def ensure_backups_dir(self) -> Path:
        out = self.backups_dir
        out.mkdir(parents=True, exist_ok=True)
        return out

    def backup_file(self, filename: str) -> Path:
        """Resolve a backup archive path under :attr:`backups_dir` (basename only)."""
        return self.backups_dir / Path(filename).name

    @property
    def user_avatars_dir(self) -> Path:
        """Uploaded user portraits: ``~/.happyclaw/avatars/users/``."""
        return self.root / "avatars" / "users"

    @property
    def role_avatars_dir(self) -> Path:
        """Uploaded role portraits: ``~/.happyclaw/avatars/roles/``."""
        return self.root / "avatars" / "roles"

    @property
    def group_avatars_dir(self) -> Path:
        """Uploaded user-group portraits: ``~/.happyclaw/avatars/groups/``."""
        return self.root / "avatars" / "groups"

    @property
    def skill_package_avatars_dir(self) -> Path:
        """Uploaded skill-package portraits: ``~/.happyclaw/avatars/skill_packages/``."""
        return self.root / "avatars" / "skill_packages"

    @property
    def knowledge_base_avatars_dir(self) -> Path:
        """Uploaded knowledge-base portraits: ``~/.happyclaw/avatars/knowledge_bases/``."""
        return self.root / "avatars" / "knowledge_bases"

    @property
    def bridge_avatars_dir(self) -> Path:
        """Uploaded Bridge connection portraits: ``~/.happyclaw/avatars/bridge/``."""
        return self.root / "avatars" / "bridge"

    @property
    def ssl_dir(self) -> Path:
        """TLS certificates and ACME account keys: ``~/.happyclaw/ssl/``."""
        return self.root / "ssl"

    def ensure_ssl_dir(self) -> Path:
        out = self.ssl_dir
        out.mkdir(parents=True, exist_ok=True)
        return out

    @property
    def connector_cli_dir(self) -> Path:
        """Per-instance CLI config roots: ``~/.happyclaw/connector-cli/``."""
        return self.root / "connector-cli"

    def connector_cli_instance_dir(self, kind: str, instance_key: str) -> Path:
        """Isolated config dir for one connector CLI instance."""
        safe_kind = Path(kind).name
        safe_key = (
            "".join(ch if ch.isalnum() or ch in "-_" else "_" for ch in instance_key)[:80]
            or "default"
        )
        return self.connector_cli_dir / safe_kind / safe_key

    def ensure_connector_cli_instance_dir(self, kind: str, instance_key: str) -> Path:
        out = self.connector_cli_instance_dir(kind, instance_key)
        out.mkdir(parents=True, exist_ok=True)
        return out
