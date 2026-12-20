"""Skill import failures must surface friendly Chinese copy, not raw errors."""

from __future__ import annotations

from urllib.error import URLError

from happyclaw.infra.skills.skill_packages import (
    SkillPackageError,
    SkillPackageTooLarge,
    skill_import_failure_reason,
)


def test_package_too_large_has_its_own_reason() -> None:
    exc = SkillPackageTooLarge("SkillHub package uncompressed size exceeds 64 MB")

    assert skill_import_failure_reason(exc) == "技能包超出体积限制。"


def test_package_error_hides_archive_details() -> None:
    exc = SkillPackageError("unsafe skill package path: ../escape.md")

    reason = skill_import_failure_reason(exc)

    assert reason == "技能包内容不完整或格式不正确。"
    assert "escape.md" not in reason


def test_value_error_points_at_invalid_metadata() -> None:
    reason = skill_import_failure_reason(ValueError("invalid version: latest"))

    assert "latest" not in reason
    assert "不合法" in reason


def test_runtime_error_points_at_install_step() -> None:
    reason = skill_import_failure_reason(RuntimeError("harness exploded"))

    assert "harness exploded" not in reason
    assert "异常" in reason


def test_network_errors_are_reported_as_download_failure() -> None:
    reason = skill_import_failure_reason(URLError("getaddrinfo failed"))

    assert reason == "下载技能包失败，请检查网络或来源地址。"
    assert "getaddrinfo" not in reason
