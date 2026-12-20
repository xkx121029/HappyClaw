"""Policy: defaults, round-trip and trust-level downgrades."""

from __future__ import annotations

from happyclaw.infra.evolution.policy import (
    POLICY_DEFAULTS,
    effective_level,
    read_policy,
    write_policy,
)


class FakeSettings:
    def __init__(self) -> None:
        self.data: dict[str, str] = {}

    def get(self, key: str) -> str | None:
        return self.data.get(key)

    def set(self, key: str, value: str) -> None:
        self.data[key] = value


def test_defaults_without_settings() -> None:
    policy = read_policy(None)
    assert policy == POLICY_DEFAULTS
    assert policy["trust_level"] == "L1"
    assert policy["eval_on_apply"] is True


def test_roundtrip_and_validation() -> None:
    settings = FakeSettings()
    policy = write_policy(
        settings,
        {
            "trust_level": "l3",
            "auto_apply": True,
            "daily_issue_limit": 9,
            "bogus": 1,
        },
    )
    assert policy["trust_level"] == "L3"
    assert policy["auto_apply"] is True
    assert policy["daily_issue_limit"] == 9
    assert "evolution.bogus" not in settings.data

    write_policy(settings, {"trust_level": "L9"})
    assert read_policy(settings)["trust_level"] == "L3"


def test_effective_level_downgrades() -> None:
    base = dict(POLICY_DEFAULTS, trust_level="L4")
    assert effective_level(
        base, code_lab=True, build=True, canary=True, trust_ok=True
    ) == ("L4", None)
    assert effective_level(
        base, code_lab=False, build=True, canary=True, trust_ok=True
    ) == ("L1", "code_lab_disabled")
    assert effective_level(
        base, code_lab=True, build=False, canary=True, trust_ok=True
    ) == ("L2", "build_disabled")
    assert effective_level(
        base, code_lab=True, build=True, canary=False, trust_ok=True
    ) == ("L3", "canary_unavailable")
    assert effective_level(
        base, code_lab=True, build=True, canary=True, trust_ok=False
    ) == ("L0", "trust_root_mismatch")
    assert effective_level(
        dict(base, eval_on_apply=False),
        code_lab=True,
        build=True,
        canary=True,
        trust_ok=True,
    ) == ("L0", "eval_disabled")
