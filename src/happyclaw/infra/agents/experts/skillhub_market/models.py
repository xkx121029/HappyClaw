"""SkillHub skillset data model and raw payload normalization."""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any

from happyclaw.infra.agents.experts.catalog import scene_expert_avatar_url
from happyclaw.infra.agents.experts.skillhub_market.prompts import (
    _expert_label_en,
    _expert_label_zh,
    _expert_summary_en,
    quick_prompts_for_skillset,
    task_examples_for_skillset,
)
from happyclaw.infra.agents.experts.skillhub_market.scenes import (
    _scene_color,
    _scene_icon_name,
    market_expert_id,
)
from happyclaw.infra.skills.install import valid_skillhub_icon_url


@dataclass(frozen=True)
class SkillHubSkillset:
    slug: str
    display_name: str
    display_name_en: str = ""
    summary: str = ""
    summary_en: str = ""
    scene: str = ""
    sub_scene: str = ""
    content: str = ""
    content_en: str = ""
    icon_url: str = ""
    skill_slugs: tuple[str, ...] = ()
    skill_count: int = 0
    raw: dict[str, Any] = field(default_factory=dict)

    @property
    def expert_id(self) -> str:
        return market_expert_id(self.slug)

    def api_dict(self, *, include_content: bool = False) -> dict[str, Any]:
        name_zh = _expert_label_zh(self)
        name_en = _expert_label_en(self)
        out: dict[str, Any] = {
            "id": self.expert_id,
            "slug": self.slug,
            "label": {
                "zh": name_zh,
                "en": name_en,
            },
            "description": {
                "zh": self.summary,
                "en": _expert_summary_en(self, name_en),
            },
            "scene": self.scene,
            "sub_scene": self.sub_scene,
            "icon_url": skillhub_portrait_url(self),
            "icon_name": _scene_icon_name(self.scene),
            "color": _scene_color(self.scene),
            "skill_slugs": list(self.skill_slugs),
            "skill_count": self.skill_count or len(self.skill_slugs),
            "source": "skillhub",
            "task_examples": task_examples_for_skillset(self),
        }
        if include_content:
            out["content"] = {"zh": self.content, "en": self.content_en}
            out["quick_prompts"] = quick_prompts_for_skillset(self)
        return out


def skillhub_portrait_url(item: SkillHubSkillset) -> str | None:
    """Prefer SkillHub CDN ``iconUrl``; fall back to a bundled scene portrait."""
    upstream = str(item.icon_url or "").strip()
    if upstream and valid_skillhub_icon_url(upstream):
        return upstream
    return scene_expert_avatar_url(item.scene)


def _skillset_from_raw(raw: dict[str, Any]) -> SkillHubSkillset:
    skill_slugs = raw.get("skillSlugs")
    if not isinstance(skill_slugs, list):
        skill_slugs = []
    cleaned_slugs = tuple(str(s).strip() for s in skill_slugs if str(s).strip())
    return SkillHubSkillset(
        slug=str(raw.get("slug") or "").strip(),
        display_name=str(raw.get("displayName") or raw.get("name") or "").strip(),
        display_name_en=str(raw.get("displayNameEn") or "").strip(),
        summary=str(raw.get("summary") or raw.get("description") or "").strip(),
        summary_en=str(raw.get("summaryEn") or "").strip(),
        scene=str(raw.get("scene") or "").strip(),
        sub_scene=str(raw.get("subScene") or raw.get("sub_scene") or "").strip(),
        content=str(raw.get("content") or "").strip(),
        content_en=str(raw.get("contentEn") or "").strip(),
        icon_url=str(raw.get("iconUrl") or "").strip(),
        skill_slugs=cleaned_slugs,
        skill_count=_coerce_nonneg_int(raw.get("skillCount"), default=len(cleaned_slugs)),
        raw=raw,
    )


def _coerce_positive_int(value: Any) -> int | None:
    try:
        out = int(value)
    except (TypeError, ValueError):
        return None
    return out if out > 0 else None


def _coerce_nonneg_int(value: Any, *, default: int) -> int:
    try:
        out = int(value)
    except (TypeError, ValueError):
        return default
    return out if out >= 0 else default
