"""Agent-scoped settings: stores, profile columns, runtime knobs, tool catalog.

Re-exports are lazy (PEP 562): the package ``__init__`` used to import
``acp``/``langfuse``/``media_generation`` eagerly, which dragged the harness and
httpx into every boot path that only needed ``settings.profile`` (e.g. the
migration backfill, ~1.7s pre-listen). All in-repo consumers import the concrete
submodules directly; these re-exports stay available on first attribute access.
"""

from __future__ import annotations

from importlib import import_module
from typing import TYPE_CHECKING, Any

if TYPE_CHECKING:
    from happyclaw.infra.agents.settings.acp import ACPSettingsStore
    from happyclaw.infra.agents.settings.langfuse import (
        LangfuseSettings,
        LangfuseSettingsStore,
    )
    from happyclaw.infra.agents.settings.media_generation import (
        MEDIA_PROVIDER_PRESETS,
        MediaGenerationSettings,
        MediaGenerationSettingsStore,
        MediaProviderName,
        MediaProviderSettings,
        MediaProviderUpdate,
    )

_LAZY_EXPORTS: dict[str, str] = {
    "ACPSettingsStore": "happyclaw.infra.agents.settings.acp",
    "LangfuseSettings": "happyclaw.infra.agents.settings.langfuse",
    "LangfuseSettingsStore": "happyclaw.infra.agents.settings.langfuse",
    "verify_langfuse_credentials": "happyclaw.infra.agents.settings.langfuse",
    "MEDIA_PROVIDER_PRESETS": "happyclaw.infra.agents.settings.media_generation",
    "MediaGenerationSettings": "happyclaw.infra.agents.settings.media_generation",
    "MediaGenerationSettingsStore": "happyclaw.infra.agents.settings.media_generation",
    "MediaProviderName": "happyclaw.infra.agents.settings.media_generation",
    "MediaProviderSettings": "happyclaw.infra.agents.settings.media_generation",
    "MediaProviderUpdate": "happyclaw.infra.agents.settings.media_generation",
}

__all__ = [
    "ACPSettingsStore",
    "MEDIA_PROVIDER_PRESETS",
    "LangfuseSettings",
    "LangfuseSettingsStore",
    "MediaGenerationSettings",
    "MediaGenerationSettingsStore",
    "MediaProviderName",
    "MediaProviderSettings",
    "MediaProviderUpdate",
    "verify_langfuse_credentials",
]


def __getattr__(name: str) -> Any:
    module_path = _LAZY_EXPORTS.get(name)
    if module_path is None:
        raise AttributeError(f"module {__name__!r} has no attribute {name!r}")
    value = getattr(import_module(module_path), name)
    globals()[name] = value
    return value


def __dir__() -> list[str]:
    return sorted(set(globals()) | set(__all__))
