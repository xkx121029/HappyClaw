"""Expert capability registry.

Capabilities are the planner's contract with an expert: what it can do, which
tools and skills it brings, and what model tier it expects. They are stored in
``agents.capabilities_json`` and inferred from the name/description when an
older expert has no explicit manifest.
"""

from __future__ import annotations

import json
from typing import Any

DEFAULT_MODEL_TIER = "standard"

# Domain tags stay small and stable so the planner can score them. Each entry
# lists the Chinese and English words that imply the domain.
DOMAIN_KEYWORDS: dict[str, tuple[str, ...]] = {
    "coding": (
        "代码",
        "编程",
        "开发",
        "实现",
        "重构",
        "修复",
        "bug",
        "code",
        "coding",
        "develop",
        "refactor",
        "implement",
        "debug",
    ),
    "testing": ("测试", "用例", "回归", "test", "qa", "regression"),
    "ops": (
        "运维",
        "部署",
        "服务器",
        "容器",
        "docker",
        "日志",
        "监控",
        "备份",
        "ops",
        "deploy",
        "server",
        "monitor",
        "backup",
    ),
    "research": (
        "调研",
        "研究",
        "检索",
        "竞品",
        "论文",
        "资料",
        "research",
        "search",
        "survey",
        "paper",
    ),
    "writing": (
        "写作",
        "写",
        "文案",
        "报告",
        "周报",
        "文档",
        "翻译",
        "润色",
        "write",
        "writing",
        "report",
        "doc",
        "translate",
        "copy",
    ),
    "data": (
        "数据",
        "表格",
        "sql",
        "统计",
        "分析",
        "可视化",
        "清洗",
        "data",
        "excel",
        "analysis",
        "chart",
    ),
    "design": ("设计", "ui", "ux", "原型", "图标", "design", "prototype", "icon"),
    "docs": ("文档", "手册", "说明", "docs", "manual", "readme"),
    "meeting": ("会议", "纪要", "日程", "meeting", "minutes", "calendar"),
    "security": ("安全", "审计", "漏洞", "合规", "security", "audit", "vulnerability"),
    "product": ("产品", "需求", "规划", "product", "roadmap", "requirement"),
    "finance": ("财务", "预算", "invoice", "finance", "budget", "报表"),
    "legal": ("法务", "合同", "legal", "contract"),
    "browser": ("浏览器", "网页", "browser", "web", "scrape"),
    "desktop": ("桌面", "desktop", "remote desktop"),
    "mobile": ("手机", "移动端", "mobile", "android", "ios"),
}

_TEAM_HINTS = (
    "团队",
    "组团",
    "一起",
    "多人",
    "协作",
    "分别",
    "同时",
    "多个专家",
    "team",
    "together",
    "collaborate",
    "multiple experts",
)

_MULTI_DOMAIN_HINTS = ("然后", "并且", "同时", "分别", "再", "and then", "then")


def _as_list(value: Any) -> list[str]:
    if isinstance(value, str):
        text = value.strip()
        return [text] if text else []
    if not isinstance(value, (list, tuple, set)):
        return []
    out: list[str] = []
    seen: set[str] = set()
    for item in value:
        text = str(item or "").strip()
        if not text or text in seen:
            continue
        seen.add(text)
        out.append(text)
    return out


def normalize_capabilities(raw: Any) -> dict[str, Any]:
    """Coerce a manifest/JSON value into the canonical capability shape."""
    data: dict[str, Any] = {}
    if isinstance(raw, str) and raw.strip():
        try:
            parsed = json.loads(raw)
        except (TypeError, ValueError):
            parsed = {}
        if isinstance(parsed, dict):
            data = parsed
    elif isinstance(raw, dict):
        data = raw
    tier = str(data.get("model_tier") or DEFAULT_MODEL_TIER).strip()
    if tier not in {"cheap", "standard", "strong"}:
        tier = DEFAULT_MODEL_TIER
    io = data.get("io")
    return {
        "domains": _as_list(data.get("domains")),
        "tools": _as_list(data.get("tools")),
        "skills": _as_list(data.get("skills")),
        "model_tier": tier,
        "io": io if isinstance(io, dict) else {},
    }


def infer_domains(text: str) -> list[str]:
    lowered = str(text or "").casefold()
    if not lowered.strip():
        return []
    hits: list[str] = []
    for domain, keywords in DOMAIN_KEYWORDS.items():
        if any(keyword.casefold() in lowered for keyword in keywords):
            hits.append(domain)
    return hits


def capabilities_for_row(row: Any) -> dict[str, Any]:
    """Persisted capabilities, falling back to an inference from the profile."""
    raw = getattr(row, "capabilities_json", None)
    caps = normalize_capabilities(raw)
    if not caps["domains"]:
        profile = " ".join(
            str(getattr(row, field, "") or "")
            for field in ("name", "description", "template_name")
        )
        caps["domains"] = infer_domains(profile)
    return caps


def capability_summary(caps: dict[str, Any]) -> str:
    domains = "、".join(caps.get("domains") or []) or "通用"
    skills = caps.get("skills") or []
    if skills:
        return f"{domains} · {len(skills)} 项技能"
    return domains


def looks_like_team_request(text: str, domains: list[str]) -> bool:
    lowered = str(text or "").casefold()
    if any(hint in lowered for hint in _TEAM_HINTS) and len(domains) >= 1:
        return True
    if len(domains) >= 2:
        return True
    return any(hint in lowered for hint in _MULTI_DOMAIN_HINTS) and len(domains) >= 2


__all__ = [
    "DEFAULT_MODEL_TIER",
    "DOMAIN_KEYWORDS",
    "capabilities_for_row",
    "capability_summary",
    "infer_domains",
    "looks_like_team_request",
    "normalize_capabilities",
]
