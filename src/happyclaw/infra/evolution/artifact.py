"""Inspect a build artifact: size, sha256 and the version encoded in its name."""

from __future__ import annotations

import hashlib
from pathlib import Path
from typing import Any


def version_from_filename(name: str) -> str:
    """``happyclaw-1.2.3-py3-none-any.whl`` -> ``1.2.3``."""
    parts = name.split("-")
    return parts[1] if len(parts) >= 2 else ""


def inspect_artifact(path: Path) -> dict[str, Any]:
    blob = path.read_bytes()
    return {
        "path": str(path),
        "name": path.name,
        "size": len(blob),
        "sha256": hashlib.sha256(blob).hexdigest(),
        "version": version_from_filename(path.name),
    }


__all__ = ["inspect_artifact", "version_from_filename"]
