"""Data models for skills hub search results and resolved bundles."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass
class HubSkillResult:
    slug: str
    name: str
    description: str = ""
    version: str = ""
    source_url: str = ""


@dataclass
class BundleResolveResult:
    """Resolved skill bundle ready for workspace upload."""

    name: str
    uploads: list[tuple[str, bytes]]
    source_url: str
