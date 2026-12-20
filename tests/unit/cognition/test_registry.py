"""Registry: plugs, dependency order and health probes."""

from __future__ import annotations

import pytest

from happyclaw.infra.cognition.registry import (
    Capability,
    CapabilityRegistry,
    ModuleHealth,
)


def test_register_and_dependency_order() -> None:
    registry = CapabilityRegistry()
    registry.register(Capability(name="memory", version="1"))
    registry.register(Capability(name="reasoning", version="1", requires=("memory",)))
    registry.register(Capability(name="fusion", version="1"))

    assert [item.name for item in registry.list_capabilities()] == [
        "fusion",
        "memory",
        "reasoning",
    ]
    assert registry.get("reasoning") is not None
    snapshot = {item["name"]: item for item in registry.snapshot()}
    assert snapshot["reasoning"]["requires"] == ["memory"]


def test_duplicate_and_missing_dependency_are_rejected() -> None:
    registry = CapabilityRegistry()
    registry.register(Capability(name="a", version="1"))
    with pytest.raises(ValueError, match="already registered"):
        registry.register(Capability(name="a", version="2"))
    with pytest.raises(ValueError, match="missing dependencies"):
        registry.register(Capability(name="b", version="1", requires=("ghost",)))


def test_unregister_and_health_probe() -> None:
    registry = CapabilityRegistry()
    registry.register(
        Capability(name="flaky", version="1", probe=lambda: False)
    )
    registry.register(Capability(name="solid", version="1"))
    assert registry.get("flaky").health() is False
    assert registry.get("solid").health() is True
    assert registry.unregister("flaky") is True
    assert registry.unregister("flaky") is False
    assert registry.get("flaky") is None


def test_probe_can_report_detail_and_metrics() -> None:
    registry = CapabilityRegistry()
    registry.register(
        Capability(
            name="rich",
            version="1",
            probe=lambda: ModuleHealth(ok=False, detail="磁盘满", metrics={"free": 0}),
        )
    )
    snapshot = registry.snapshot()[0]
    assert snapshot["healthy"] is False
    assert snapshot["health"]["detail"] == "磁盘满"
    assert snapshot["health"]["metrics"] == {"free": 0}


def test_probe_exception_is_reported_not_raised() -> None:
    def boom() -> ModuleHealth:
        raise RuntimeError("探针炸了")

    registry = CapabilityRegistry()
    registry.register(Capability(name="broken", version="1", probe=boom))
    snapshot = registry.snapshot()[0]
    assert snapshot["healthy"] is False
    assert "探针炸了" in snapshot["health"]["detail"]


def test_missing_dependency_can_be_deferred() -> None:
    registry = CapabilityRegistry()
    registry.register(
        Capability(name="plugin", version="1", requires=("base",)), allow_missing=True
    )
    assert registry.missing() == {"plugin": ("base",)}
    snapshot = registry.snapshot()[0]
    assert snapshot["healthy"] is False
    assert snapshot["missing"] == ["base"]
    # Once the base arrives the plugin becomes healthy.
    registry.register(Capability(name="base", version="1"))
    assert registry.missing() == {}
    assert registry.healthy() is True


def test_cycle_is_rejected_at_registration() -> None:
    registry = CapabilityRegistry()
    registry.register(Capability(name="a", version="1"))
    registry.register(Capability(name="b", version="1", requires=("a",)))
    with pytest.raises(ValueError, match="cycle"):
        registry.register(
            Capability(name="a", version="2", requires=("b",)), replace=True
        )
