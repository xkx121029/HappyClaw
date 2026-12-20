"""Filesystem layout for the cognitive layer."""

from __future__ import annotations

from pathlib import Path

from happyclaw.infra.utils.paths import PathLayout


def cognition_root(paths: PathLayout) -> Path:
    """``~/.happyclaw/cognition`` — memory, knowledge and benchmark reports."""
    return paths.root / "cognition"


__all__ = ["cognition_root"]
