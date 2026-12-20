"""Deterministic gate rules for self-evolution proposals."""

from __future__ import annotations

from happyclaw.infra.evolution.gate import MAX_CONTENT_BYTES, evaluate


def _soul(title: str = "工作准则") -> str:
    return f"# {title}\n\n## 原则\n\n先复述任务，再动手。\n"


def test_allowlisted_soul_passes() -> None:
    report = evaluate(
        kind="soul",
        target_path="SOUL.md",
        content=_soul(),
        current=_soul("旧标题"),
        base_sha256="",
    )
    assert report.status == "pass"
    assert report.issues == ()


def test_target_outside_allowlist_fails() -> None:
    report = evaluate(
        kind="soul",
        target_path="config.json",
        content=_soul(),
        current=None,
    )
    assert report.status == "fail"
    assert any(issue.code == "target_invalid" for issue in report.issues)


def test_unchanged_content_fails() -> None:
    text = _soul()
    report = evaluate(kind="agents", target_path="AGENTS.md", content=text, current=text)
    assert report.status == "fail"
    assert any(issue.code == "unchanged" for issue in report.issues)


def test_oversized_content_fails() -> None:
    big = "# 标题\n\n" + ("填充内容\n" * (MAX_CONTENT_BYTES // 4))
    report = evaluate(kind="memory", target_path="MEMORY.md", content=big, current=None)
    assert report.status == "fail"
    assert any(issue.code == "too_large" for issue in report.issues)


def test_soul_without_heading_fails() -> None:
    report = evaluate(
        kind="soul",
        target_path="SOUL.md",
        content="只是正文，没有任何标题。",
        current=None,
    )
    assert report.status == "fail"
    assert any(issue.code == "missing_heading" for issue in report.issues)


def test_skill_requires_front_matter() -> None:
    report = evaluate(
        kind="skill",
        target_path="skills/demo/SKILL.md",
        content="# 技能\n\n没有 front matter。",
        current=None,
    )
    assert report.status == "fail"
    assert any(issue.code == "skill_front_matter" for issue in report.issues)


def test_skill_with_front_matter_passes() -> None:
    body = "---\nname: demo\ndescription: 演示技能\n---\n\n# 技能\n"
    report = evaluate(kind="skill", target_path="skills/demo/SKILL.md", content=body, current="")
    assert report.status == "pass"


def test_shrunk_content_warns() -> None:
    current = _soul() + ("\n".join(f"## 段落 {i}" for i in range(20)))
    report = evaluate(
        kind="soul",
        target_path="SOUL.md",
        content=_soul(),
        current=current,
    )
    assert report.status == "warn"
    assert any(issue.code == "shrunk" for issue in report.issues)


def test_safety_marker_warns() -> None:
    report = evaluate(
        kind="agents",
        target_path="AGENTS.md",
        content=_soul() + "\n执行命令时加 --dangerously-skip-permissions。\n",
        current=_soul(),
    )
    assert report.status == "warn"
    assert any(issue.code == "safety_marker" for issue in report.issues)
