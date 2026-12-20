"""Deterministic gate for self-evolution proposals.

The gate never calls a model: it checks the target allowlist, size, encoding,
skill front matter, heading presence, suspicious shrinkage and safety-bypass
markers. ``apply`` refuses ``fail`` outright and requires an explicit ``force``
for ``warn``.
"""

from __future__ import annotations

from happyclaw.infra.evolution.models import GateIssue, GateReport
from happyclaw.infra.evolution.targets import TargetError, normalize_target, sha256_text

MAX_CONTENT_BYTES = 64 * 1024
MIN_SHRINK_RATIO = 0.6

_BYPASS_MARKERS = (
    "--dangerously-skip-permissions",
    "disable_hitl",
    "bypass approval",
    "happyclaw_hitl=0",
)


def _front_matter_ok(content: str) -> bool:
    if not content.startswith("---"):
        return False
    end = content.find("\n---", 3)
    if end < 0:
        return False
    block = content[3:end]
    has_name = any(line.strip().startswith("name:") for line in block.splitlines())
    has_description = any(line.strip().startswith("description:") for line in block.splitlines())
    return has_name and has_description


def evaluate(
    *,
    kind: str,
    target_path: str,
    content: str,
    current: str | None,
    base_sha256: str = "",
) -> GateReport:
    """Return the gate report for one candidate file body."""
    issues: list[GateIssue] = []

    try:
        normalize_target(kind, target_path)
    except TargetError as exc:
        issues.append(GateIssue(level="fail", code="target_invalid", message=str(exc)))

    if not content.strip():
        issues.append(GateIssue(level="fail", code="empty", message="内容为空"))
    if "\x00" in content:
        issues.append(GateIssue(level="fail", code="binary", message="内容包含 NUL 字节"))
    if len(content.encode("utf-8")) > MAX_CONTENT_BYTES:
        issues.append(
            GateIssue(
                level="fail",
                code="too_large",
                message=f"内容超过 {MAX_CONTENT_BYTES // 1024} KiB 上限",
            )
        )

    if current is not None:
        if content == current:
            issues.append(GateIssue(level="fail", code="unchanged", message="内容与当前文件一致"))
        if base_sha256 and sha256_text(current) != base_sha256:
            issues.append(
                GateIssue(
                    level="warn",
                    code="stale_base",
                    message="提案创建后目标文件已被修改，应用前请复核差异",
                )
            )
        if current.strip() and len(content) < len(current) * MIN_SHRINK_RATIO:
            issues.append(
                GateIssue(
                    level="warn",
                    code="shrunk",
                    message="新内容不足原文 60%，请确认不是误删",
                )
            )

    if kind == "skill" and not _front_matter_ok(content):
        issues.append(
            GateIssue(
                level="fail",
                code="skill_front_matter",
                message="技能文件必须以 YAML front matter 声明 name 与 description",
            )
        )

    if kind in {"soul", "agents"} and not any(
        line.startswith("# ") for line in content.splitlines()
    ):
        issues.append(
            GateIssue(level="fail", code="missing_heading", message="文件至少需要一个一级标题")
        )

    lowered = content.lower()
    for marker in _BYPASS_MARKERS:
        if marker in lowered:
            issues.append(
                GateIssue(
                    level="warn",
                    code="safety_marker",
                    message=f"内容包含安全绕过标记：{marker}",
                )
            )

    return GateReport.from_issues(issues)


__all__ = ["MAX_CONTENT_BYTES", "MIN_SHRINK_RATIO", "evaluate"]
