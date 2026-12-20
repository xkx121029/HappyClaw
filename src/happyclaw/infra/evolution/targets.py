"""Resolve and guard the files an agent may evolve.

Only a small allowlist of files inside the expert's private workspace is
editable. Every path is normalised, checked against the allowlist and resolved
back under ``~/.happyclaw/agents/<agent_id>/`` before any read or write.
"""

from __future__ import annotations

import hashlib
import os
import re
from pathlib import Path

from happyclaw.infra.utils.paths import PathLayout

KIND_TARGETS: dict[str, tuple[str, ...]] = {
    "soul": ("SOUL.md",),
    "agents": ("AGENTS.md",),
    "memory": ("MEMORY.md", "USER.md"),
}

_SKILL_TARGET = re.compile(
    r"^skills/[A-Za-z0-9][A-Za-z0-9._-]*/(?:SKILL\.md|references/[A-Za-z0-9][A-Za-z0-9._-]*\.md)$"
)
_AGENT_ID = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$")


class TargetError(ValueError):
    """Raised when a proposal targets a file outside the allowlist."""


def evolution_root(paths: PathLayout) -> Path:
    return paths.root / "evolution"


def validate_agent_id(agent_id: str) -> str:
    value = (agent_id or "").strip()
    if not _AGENT_ID.fullmatch(value):
        raise TargetError(f"invalid agent id: {agent_id!r}")
    return value


def normalize_target(kind: str, target_path: str) -> str:
    """Return the canonical relative path for *kind*, or raise :class:`TargetError`."""
    raw = (target_path or "").strip().replace("\\", "/")
    if not raw or raw.startswith("/") or ".." in raw.split("/"):
        raise TargetError(f"target path must be relative: {target_path!r}")
    if kind in KIND_TARGETS:
        if raw not in KIND_TARGETS[kind]:
            allowed = ", ".join(KIND_TARGETS[kind])
            raise TargetError(f"{kind} proposals may only edit {allowed}")
        return raw
    if kind == "skill":
        if not _SKILL_TARGET.fullmatch(raw):
            raise TargetError(
                "skill proposals may only edit skills/<name>/SKILL.md "
                "or skills/<name>/references/<file>.md"
            )
        return raw
    raise TargetError(f"unsupported proposal kind: {kind!r}")


def resolve_target(paths: PathLayout, agent_id: str, kind: str, target_path: str) -> Path:
    """Resolve an allowlisted target inside the expert's private workspace."""
    agent = validate_agent_id(agent_id)
    relative = normalize_target(kind, target_path)
    workspace = paths.agent_workspace(agent).resolve()
    candidate = (workspace / relative).resolve()
    if workspace not in candidate.parents:
        raise TargetError(f"target escapes the agent workspace: {target_path!r}")
    return candidate


def sha256_text(text: str) -> str:
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def read_text(path: Path) -> str | None:
    try:
        # read_bytes keeps line endings intact, so a diff/snapshot round-trip is exact.
        return path.read_bytes().decode("utf-8")
    except FileNotFoundError:
        return None
    except (OSError, UnicodeDecodeError):
        return None


def write_text_atomic(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(f".{path.name}.tmp")
    # write_bytes keeps the body byte-for-byte (no newline translation).
    tmp.write_bytes(text.encode("utf-8"))
    os.replace(tmp, path)


def snapshot_text(paths: PathLayout, proposal_id: str, version: int, text: str) -> str:
    """Persist *text* as the pre-apply snapshot; return its evolution-relative path."""
    digest = sha256_text(text)[:8]
    relative = f"versions/{proposal_id}/{version}-{digest}.bak"
    target = evolution_root(paths) / relative
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes(text.encode("utf-8"))
    return relative


def read_snapshot(paths: PathLayout, relative: str) -> str | None:
    root = evolution_root(paths).resolve()
    candidate = (root / relative).resolve()
    if root not in candidate.parents:
        return None
    return read_text(candidate)


__all__ = [
    "KIND_TARGETS",
    "TargetError",
    "evolution_root",
    "normalize_target",
    "read_snapshot",
    "read_text",
    "resolve_target",
    "sha256_text",
    "snapshot_text",
    "validate_agent_id",
    "write_text_atomic",
]
