"""Backup archive manifest."""

from __future__ import annotations

import json
from dataclasses import asdict, dataclass, field
from typing import Any

MANIFEST_VERSION = 1


@dataclass
class AgentBackupEntry:
    agent_id: str
    name: str
    workspace_included: bool = True


@dataclass
class ExternalProjectEntry:
    project_id: str
    root_dir: str


@dataclass
class BackupManifest:
    manifest_version: int
    happyclaw_version: str
    schema_version: int
    created_at: str
    home: str
    db_file: str = "db/happyclaw.db"
    database_driver: str = "sqlite"
    database_dump_format: str = "sqlite_file"
    agents: list[AgentBackupEntry] = field(default_factory=list)
    includes_config: bool = True
    includes_env: bool = False
    includes_skill_packages: bool = True
    includes_plugins: bool = False
    includes_knowledge: bool = False
    includes_projects: bool = False
    includes_sessions: bool = False
    includes_projects_external: bool = False
    external_projects: list[ExternalProjectEntry] = field(default_factory=list)
    includes_chats: bool = True

    def to_json(self) -> str:
        payload: dict[str, Any] = {
            "manifest_version": self.manifest_version,
            "happyclaw_version": self.happyclaw_version,
            "schema_version": self.schema_version,
            "created_at": self.created_at,
            "home": self.home,
            "db_file": self.db_file,
            "database_driver": self.database_driver,
            "database_dump_format": self.database_dump_format,
            "includes_config": self.includes_config,
            "includes_env": self.includes_env,
            "includes_skill_packages": self.includes_skill_packages,
            "includes_plugins": self.includes_plugins,
            "includes_knowledge": self.includes_knowledge,
            "includes_projects": self.includes_projects,
            "includes_sessions": self.includes_sessions,
            "includes_projects_external": self.includes_projects_external,
            "external_projects": [asdict(e) for e in self.external_projects],
            "includes_chats": self.includes_chats,
            "agents": [asdict(a) for a in self.agents],
        }
        return json.dumps(payload, indent=2, ensure_ascii=False)

    @classmethod
    def from_dict(cls, data: dict[str, Any]) -> BackupManifest:
        agents_raw = data.get("agents") or []
        agents = [
            AgentBackupEntry(
                agent_id=str(row.get("agent_id", "")),
                name=str(row.get("name", "")),
                workspace_included=bool(row.get("workspace_included", True)),
            )
            for row in agents_raw
            if isinstance(row, dict)
        ]
        return cls(
            manifest_version=int(data.get("manifest_version", 0)),
            happyclaw_version=str(data.get("happyclaw_version", "")),
            schema_version=int(data.get("schema_version", 0)),
            created_at=str(data.get("created_at", "")),
            home=str(data.get("home", "")),
            db_file=str(data.get("db_file", "db/happyclaw.db")),
            database_driver=str(data.get("database_driver", "sqlite")),
            database_dump_format=str(data.get("database_dump_format", "sqlite_file")),
            agents=agents,
            includes_config=bool(data.get("includes_config", True)),
            includes_env=bool(data.get("includes_env", False)),
            includes_skill_packages=bool(data.get("includes_skill_packages", True)),
            # Older archives never packed ~/.happyclaw/plugins; missing key means omit on restore.
            includes_plugins=(
                bool(data["includes_plugins"]) if "includes_plugins" in data else False
            ),
            # Older archives never packed ~/.happyclaw/knowledge.
            includes_knowledge=(
                bool(data["includes_knowledge"]) if "includes_knowledge" in data else False
            ),
            # Older archives never packed ~/.happyclaw/projects or ~/.happyclaw/sessions.
            includes_projects=(
                bool(data["includes_projects"]) if "includes_projects" in data else False
            ),
            includes_sessions=(
                bool(data["includes_sessions"]) if "includes_sessions" in data else False
            ),
            # Older archives never packed project roots outside ~/.happyclaw.
            includes_projects_external=(
                bool(data["includes_projects_external"])
                if "includes_projects_external" in data
                else False
            ),
            external_projects=[
                ExternalProjectEntry(
                    project_id=str(row.get("project_id", "")),
                    root_dir=str(row.get("root_dir", "")),
                )
                for row in (data.get("external_projects") or [])
                if isinstance(row, dict)
            ],
            # Legacy archives dumped the full database; missing key means chats are present.
            includes_chats=bool(data["includes_chats"]) if "includes_chats" in data else True,
        )

    @classmethod
    def load_text(cls, text: str) -> BackupManifest:
        data = json.loads(text)
        if not isinstance(data, dict):
            msg = "manifest must be a JSON object"
            raise ValueError(msg)
        return cls.from_dict(data)
