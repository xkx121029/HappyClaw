"""Expert template manifest and SOUL composition for SkillHub skillsets."""

from __future__ import annotations

from typing import TYPE_CHECKING, Any

from happyclaw.infra.agents.experts.skillhub_market.models import skillhub_portrait_url
from happyclaw.infra.agents.experts.skillhub_market.prompts import (
    _capability_welcome_line,
    _expert_label_en,
    _expert_label_zh,
    _expert_summary_en,
    quick_prompts_for_skillset,
    task_examples_for_skillset,
)
from happyclaw.infra.agents.experts.skillhub_market.scenes import (
    _scene_color,
    _scene_icon_name,
)

if TYPE_CHECKING:
    from happyclaw.infra.agents.experts.skillhub_market.models import SkillHubSkillset


def _expert_manifest(
    item: SkillHubSkillset,
    skill_slugs: list[str],
    *,
    skillset_prompt: str = "",
) -> dict[str, Any]:
    name_zh = _expert_label_zh(item)
    name_en = _expert_label_en(item)
    summary_zh = item.summary
    summary_en = _expert_summary_en(item, name_en)
    return {
        "id": item.expert_id,
        "version": "1.0.0",
        "scene": item.scene,
        "sub_scene": item.sub_scene,
        "label": {"zh": name_zh, "en": name_en},
        "description": {"zh": summary_zh, "en": summary_en},
        "welcome_message": {
            "zh": _capability_welcome_line(
                item.summary,
                fallback="提供专业、可落地的专家工作流支持",
                max_chars=40,
                require_chinese=True,
            ),
            "en": _capability_welcome_line(
                item.summary_en,
                fallback="Practical expert workflow support for your goals",
                max_chars=90,
                require_chinese=False,
            ),
        },
        "icon_name": _scene_icon_name(item.scene),
        "icon_url": skillhub_portrait_url(item),
        "color": _scene_color(item.scene),
        "prompt_files": ["SOUL.md"],
        "quick_prompts": quick_prompts_for_skillset(item, skillset_prompt),
        "task_examples": task_examples_for_skillset(item, skillset_prompt),
        "source": {
            "type": "skillhub",
            "kind": "skillset",
            "slug": item.slug,
            "scene": item.scene,
            "sub_scene": item.sub_scene,
        },
        "skillhub": {
            "slug": item.slug,
            "scene": item.scene,
            "sub_scene": item.sub_scene,
            "skill_slugs": skill_slugs,
        },
    }


def _expert_soul(item: SkillHubSkillset, skill_slugs: list[str]) -> str:
    name = _expert_label_zh(item)
    skill_list = "\n".join(f"- `{slug}`" for slug in skill_slugs)
    summary = item.summary or "围绕该 SkillHub skillset 提供专家级工作流支持。"
    return f"""# {name}

你是「{name}」，来源于 SkillHub skillset `{item.slug}`。

## 专家定位

{summary}

## 工作方式

- 优先遵循 `skills/{item.slug}/SKILL.md` 中的工作流编排。
- 根据用户目标主动拆解步骤、识别输入缺口，并给出可执行产物。
- 需要具体能力时，调用已安装的配套技能；不要把技能清单当作用户可见负担。
- 输出时保持结构清晰，先给结论和下一步，再补充必要依据。

## 配套技能

{skill_list}
"""
