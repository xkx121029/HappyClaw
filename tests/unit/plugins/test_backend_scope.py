"""Four-level plugin backend resolution and persistence."""

from __future__ import annotations

from dataclasses import dataclass

import pytest

from happyclaw.infra.agents.plugins.backend_scope import (
    BACKEND_AGENT_PREFIX,
    BACKEND_GLOBAL_KEY,
    BACKEND_PROJECT_PREFIX,
    BACKEND_THREAD_PREFIX,
    DEFAULT_PLUGIN_BACKEND,
    backend_includes_dsh,
    backend_includes_happyclaw,
    clear_backend,
    dsh_runtime_preference,
    list_backend_overrides,
    load_backend_cache,
    normalize_backend,
    reset_backend_cache,
    resolve_backend,
    resolve_backend_for_thread,
    set_backend,
    set_dsh_runtime_preference,
)


class FakeSettings:
    def __init__(self, values: dict[str, str] | None = None) -> None:
        self.values = dict(values or {})

    def get(self, key: str) -> str | None:
        return self.values.get(key)

    def set(self, key: str, value: str) -> None:
        self.values[key] = value

    def delete(self, key: str) -> None:
        self.values.pop(key, None)

    def list_prefix(self, prefix: str) -> dict[str, str]:
        return {key: value for key, value in self.values.items() if key.startswith(prefix)}


@dataclass
class FakeThread:
    thread_id: str
    agent_id: str
    project_id: str | None = None


class FakeThreads:
    def __init__(self, rows: list[FakeThread]) -> None:
        self.rows = {row.thread_id: row for row in rows}

    def get(self, thread_id: str) -> FakeThread | None:
        return self.rows.get(thread_id)


def test_normalize_backend_accepts_known_modes_only() -> None:
    assert normalize_backend("FUSION") == "fusion"
    assert normalize_backend(" dsh ") == "dsh"
    assert normalize_backend("both") is None
    assert normalize_backend(None) is None


def test_mode_membership_helpers() -> None:
    assert backend_includes_happyclaw("happyclaw") and backend_includes_happyclaw("fusion")
    assert not backend_includes_happyclaw("dsh")
    assert backend_includes_dsh("dsh") and backend_includes_dsh("fusion")
    assert not backend_includes_dsh("happyclaw")


def test_defaults_to_happyclaw_without_any_override() -> None:
    resolved = resolve_backend(FakeSettings())
    assert resolved.mode == DEFAULT_PLUGIN_BACKEND
    assert resolved.source == "default"
    assert resolved.to_dict()["ignored"] == []


def test_thread_wins_over_every_other_scope() -> None:
    settings = FakeSettings(
        {
            BACKEND_GLOBAL_KEY: "happyclaw",
            f"{BACKEND_PROJECT_PREFIX}p1": "happyclaw",
            f"{BACKEND_AGENT_PREFIX}a1": "dsh",
            f"{BACKEND_THREAD_PREFIX}t1": "fusion",
        }
    )
    resolved = resolve_backend(
        settings, agent_id="a1", thread_id="t1", project_id="p1"
    )
    assert (resolved.mode, resolved.source, resolved.scope_id) == ("fusion", "thread", "t1")


def test_agent_wins_when_thread_has_no_override() -> None:
    settings = FakeSettings(
        {f"{BACKEND_AGENT_PREFIX}a1": "dsh", BACKEND_GLOBAL_KEY: "fusion"}
    )
    resolved = resolve_backend(settings, agent_id="a1", thread_id="t1")
    assert (resolved.mode, resolved.source) == ("dsh", "agent")


def test_project_is_used_before_global() -> None:
    settings = FakeSettings(
        {f"{BACKEND_PROJECT_PREFIX}p1": "fusion", BACKEND_GLOBAL_KEY: "happyclaw"}
    )
    resolved = resolve_backend(settings, agent_id="a1", project_id="p1")
    assert (resolved.mode, resolved.source) == ("fusion", "project")


def test_invalid_value_is_ignored_and_reported() -> None:
    settings = FakeSettings(
        {
            f"{BACKEND_THREAD_PREFIX}t1": "nonsense",
            f"{BACKEND_AGENT_PREFIX}a1": "dsh",
        }
    )
    resolved = resolve_backend(settings, agent_id="a1", thread_id="t1")
    assert resolved.mode == "dsh"
    assert resolved.source == "agent"
    assert resolved.ignored == (("thread", "nonsense"),)


def test_missing_database_degrades_to_default() -> None:
    assert resolve_backend(None, agent_id="a1").mode == DEFAULT_PLUGIN_BACKEND


def test_resolve_for_thread_reads_the_project_id() -> None:
    settings = FakeSettings({f"{BACKEND_PROJECT_PREFIX}p1": "fusion"})
    threads = FakeThreads([FakeThread("t1", "a1", "p1")])
    resolved = resolve_backend_for_thread(settings, threads, agent_id="a1", thread_id="t1")
    assert (resolved.mode, resolved.source) == ("fusion", "project")


def test_resolve_for_thread_ignores_a_mismatched_agent() -> None:
    settings = FakeSettings({f"{BACKEND_PROJECT_PREFIX}p1": "fusion"})
    threads = FakeThreads([FakeThread("t1", "other", "p1")])
    resolved = resolve_backend_for_thread(settings, threads, agent_id="a1", thread_id="t1")
    assert resolved.mode == DEFAULT_PLUGIN_BACKEND


def test_set_and_clear_override() -> None:
    settings = FakeSettings()
    set_backend(settings, scope="agent", mode="dsh", scope_id="a1")
    assert settings.values[f"{BACKEND_AGENT_PREFIX}a1"] == "dsh"
    assert list_backend_overrides(settings) == {"plugins.backend.agent.a1": "dsh"}
    clear_backend(settings, scope="agent", scope_id="a1")
    assert settings.values == {}


def test_set_rejects_unknown_mode_and_missing_scope_id() -> None:
    settings = FakeSettings()
    with pytest.raises(ValueError):
        set_backend(settings, scope="agent", mode="nope", scope_id="a1")
    with pytest.raises(ValueError):
        set_backend(settings, scope="agent", mode="dsh")


def test_dsh_runtime_preference_round_trip() -> None:
    settings = FakeSettings()
    assert dsh_runtime_preference(settings) is None
    set_dsh_runtime_preference(settings, True)
    assert dsh_runtime_preference(settings) is True
    set_dsh_runtime_preference(settings, False)
    assert dsh_runtime_preference(settings) is False
    set_dsh_runtime_preference(settings, None)
    assert dsh_runtime_preference(settings) is None


class ExplodingSettings(FakeSettings):
    def get(self, key: str) -> str | None:
        raise AssertionError("graph builds must not touch SQLite")

    def list_prefix(self, prefix: str) -> dict[str, str]:
        raise AssertionError("graph builds must not touch SQLite")


def test_cache_only_resolution_never_hits_the_database() -> None:
    reset_backend_cache()
    resolved = resolve_backend(ExplodingSettings(), agent_id="a1", allow_db=False)
    assert resolved.mode == DEFAULT_PLUGIN_BACKEND


def test_boot_snapshot_serves_overrides_without_database_reads() -> None:
    reset_backend_cache()
    settings = FakeSettings({f"{BACKEND_AGENT_PREFIX}a1": "dsh"})
    load_backend_cache(settings)
    try:
        resolved = resolve_backend(ExplodingSettings(), agent_id="a1", allow_db=False)
        # The snapshot belongs to the boot repo, so a different repo falls back
        # to the default instead of borrowing another process' overrides.
        assert resolved.mode == DEFAULT_PLUGIN_BACKEND
        resolved = resolve_backend(settings, agent_id="a1", allow_db=False)
        assert (resolved.mode, resolved.source) == ("dsh", "agent")
    finally:
        reset_backend_cache()


def test_writes_update_the_boot_snapshot() -> None:
    reset_backend_cache()
    settings = FakeSettings()
    load_backend_cache(settings)
    try:
        set_backend(settings, scope="global", mode="fusion")
        assert resolve_backend(settings, allow_db=False).mode == "fusion"
        clear_backend(settings, scope="global")
        assert resolve_backend(settings, allow_db=False).mode == DEFAULT_PLUGIN_BACKEND
    finally:
        reset_backend_cache()
