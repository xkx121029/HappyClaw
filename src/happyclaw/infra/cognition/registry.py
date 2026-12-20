"""A small capability registry for the cognitive layer.

Every cognitive feature (fusion, memory, knowledge, reasoning, evaluation)
registers itself with a name, a version, its dependencies and a health probe.
The service and the HTTP layer read the registry instead of importing concrete
classes, which is what keeps new modules pluggable without touching the core.

A probe returns :class:`ModuleHealth` rather than a bare boolean, so an
unhealthy module can say *why* and report the numbers behind the verdict.
Probes must be cheap and side-effect free: they run on every ``/status`` call.
"""

from __future__ import annotations

from collections.abc import Callable, Sequence
from dataclasses import dataclass, field
from typing import Any


@dataclass(frozen=True)
class ModuleHealth:
    """Verdict of one module's self-check."""

    ok: bool
    detail: str = ""
    metrics: dict[str, Any] = field(default_factory=dict)

    def to_dict(self) -> dict[str, Any]:
        return {"ok": self.ok, "detail": self.detail, "metrics": dict(self.metrics)}


#: A probe may return a bare boolean or a full verdict.
Probe = Callable[[], "bool | ModuleHealth"]


@dataclass(frozen=True)
class Capability:
    name: str
    version: str
    description: str = ""
    requires: tuple[str, ...] = ()
    probe: Probe | None = field(default=None, compare=False, repr=False)

    def diagnose(self) -> ModuleHealth:
        """Run the probe; a probe that raises is unhealthy, not fatal."""
        if self.probe is None:
            return ModuleHealth(ok=True, detail="未提供健康探针")
        try:
            result = self.probe()
        except Exception as exc:  # noqa: BLE001 - a probe must never break status calls
            return ModuleHealth(ok=False, detail=f"探针异常：{exc}")
        if isinstance(result, ModuleHealth):
            return result
        return ModuleHealth(ok=bool(result))

    def health(self) -> bool:
        return self.diagnose().ok

    def to_dict(self, *, missing: Sequence[str] = ()) -> dict[str, Any]:
        health = self.diagnose()
        if missing:
            # A module whose dependencies are absent cannot be trusted even if
            # its own probe passes.
            health = ModuleHealth(
                ok=False,
                detail="缺少依赖：" + "、".join(missing),
                metrics=health.metrics,
            )
        return {
            "name": self.name,
            "version": self.version,
            "description": self.description,
            "requires": list(self.requires),
            "missing": list(missing),
            "healthy": health.ok,
            "health": health.to_dict(),
        }


class CapabilityRegistry:
    """Name-keyed registry with dependency-ordered listing."""

    def __init__(self) -> None:
        self._capabilities: dict[str, Capability] = {}

    def register(
        self,
        capability: Capability,
        *,
        replace: bool = False,
        allow_missing: bool = False,
    ) -> Capability:
        """Add one module.

        ``allow_missing`` defers dependency resolution: a plugin may be
        registered before the module it builds on, and the snapshot reports the
        gap instead of refusing the registration. Cycles are always rejected,
        because no ordering could satisfy them.
        """
        name = (capability.name or "").strip()
        if not name:
            raise ValueError("capability name must not be empty")
        if name in self._capabilities and not replace:
            raise ValueError(f"capability already registered: {name}")
        if self._would_cycle(name, capability.requires):
            raise ValueError(f"dependency cycle at {name}")
        missing = self.missing_for(capability)
        if missing and not allow_missing:
            raise ValueError(f"missing dependencies for {name}: {', '.join(missing)}")
        self._capabilities[name] = capability
        return capability

    def unregister(self, name: str) -> bool:
        return self._capabilities.pop(name, None) is not None

    def get(self, name: str) -> Capability | None:
        return self._capabilities.get(name)

    def missing_for(self, capability: Capability) -> tuple[str, ...]:
        return tuple(
            dependency
            for dependency in capability.requires
            if dependency not in self._capabilities
        )

    def missing(self) -> dict[str, tuple[str, ...]]:
        """Modules whose declared dependencies are not registered."""
        gaps = {
            name: self.missing_for(capability)
            for name, capability in self._capabilities.items()
        }
        return {name: gap for name, gap in gaps.items() if gap}

    def list_capabilities(self) -> list[Capability]:
        return [self._capabilities[name] for name in self._order()]

    def snapshot(self) -> list[dict[str, Any]]:
        gaps = self.missing()
        return [
            capability.to_dict(missing=gaps.get(capability.name, ()))
            for capability in self.list_capabilities()
        ]

    def healthy(self) -> bool:
        """True when every registered module reports healthy."""
        return all(item["healthy"] for item in self.snapshot())

    def _would_cycle(self, name: str, requires: Sequence[str]) -> bool:
        """Whether adding *name* would close a dependency loop."""
        stack = list(requires)
        seen: set[str] = set()
        while stack:
            current = stack.pop()
            if current == name:
                return True
            if current in seen or current not in self._capabilities:
                continue
            seen.add(current)
            stack.extend(self._capabilities[current].requires)
        return False

    def _order(self) -> list[str]:
        ordered: list[str] = []
        visiting: set[str] = set()
        visited: set[str] = set()

        def visit(name: str) -> None:
            if name in visited:
                return
            if name in visiting:
                raise ValueError(f"dependency cycle at {name}")
            visiting.add(name)
            for dependency in self._capabilities[name].requires:
                if dependency in self._capabilities:
                    visit(dependency)
            visiting.discard(name)
            visited.add(name)
            ordered.append(name)

        for name in sorted(self._capabilities):
            visit(name)
        return ordered


__all__ = ["Capability", "CapabilityRegistry", "ModuleHealth", "Probe"]
