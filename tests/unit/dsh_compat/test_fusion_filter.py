"""Fusion filtering: only the DSH bundles enabled for one agent are exposed."""

from __future__ import annotations

from dataclasses import dataclass, field

import pytest

from happyclaw.infra.agents.plugins.plugin_tool_defaults import dsh_allowed_plugin_ids
from happyclaw.infra.dsh.compat import tools as compat_tools


def test_dsh_allowed_ids_default_to_none_without_switches() -> None:
    assert dsh_allowed_plugin_ids({}) is None
    assert dsh_allowed_plugin_ids({"weather": {"enabled": True}}) is None


def test_dsh_allowed_ids_follow_per_plugin_switches() -> None:
    config = {
        "dsh:a": {"enabled": True},
        "dsh:b": {"enabled": False},
        "dsh:c": {},
    }
    assert dsh_allowed_plugin_ids(config) == {"dsh:a", "dsh:c"}


def test_unknown_switches_do_not_fall_back_to_default_on() -> None:
    # An explicit list of DSH switches is authoritative: a plugin not listed
    # stays unmounted instead of being silently enabled.
    config = {"dsh:a": {"enabled": False}}
    assert dsh_allowed_plugin_ids(config) == set()


@dataclass
class FakeState:
    plugin_id: str
    native_id: str
    host_state: str = "mounted"
    tools: list[dict] = field(
        default_factory=lambda: [
            {
                "name": "run",
                "description": "run it",
                "parameters": {"type": "object", "properties": {}},
            }
        ]
    )


class FakeRegistry:
    def __init__(self, states: list[FakeState]) -> None:
        self.states = states
        self.calls: list[object] = []

    def ensure_started(self, plugin_ids=None):
        self.calls.append(plugin_ids)
        return self.states


@pytest.fixture
def fake_tools(monkeypatch: pytest.MonkeyPatch):
    states = [
        FakeState("dsh:a", "a"),
        FakeState("dsh:b", "b"),
    ]
    registry = FakeRegistry(states)
    monkeypatch.setattr(compat_tools, "compat_enabled", lambda: True)
    monkeypatch.setattr(compat_tools, "get_registry", lambda: registry)
    return registry


def test_tools_are_filtered_to_allowed_plugins(fake_tools: FakeRegistry) -> None:
    exposed = compat_tools.compat_structured_tools(
        reserved=[],
        allowed_plugin_ids={"dsh:a"},
    )
    assert [tool.name for tool in exposed] == ["dsh_compat_a_run"]
    assert fake_tools.calls == [{"dsh:a"}]


def test_tools_include_every_mounted_bundle_when_unfiltered(fake_tools: FakeRegistry) -> None:
    exposed = compat_tools.compat_structured_tools(reserved=[])
    assert sorted(tool.name for tool in exposed) == [
        "dsh_compat_a_run",
        "dsh_compat_b_run",
    ]
    assert fake_tools.calls == [None]


def test_empty_allowed_set_exposes_nothing(fake_tools: FakeRegistry) -> None:
    exposed = compat_tools.compat_structured_tools(
        reserved=[],
        allowed_plugin_ids=set(),
    )
    assert exposed == []
    assert fake_tools.calls == [set()]
