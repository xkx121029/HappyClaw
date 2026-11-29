"""Expert label/welcome copy, quick prompts, and task examples for skillsets."""

from __future__ import annotations

import re
from typing import TYPE_CHECKING, Any

from happyclaw.infra.agents.experts.catalog import (
    default_task_examples,
    snap_task_examples,
)

if TYPE_CHECKING:
    from happyclaw.infra.agents.experts.skillhub_market.models import SkillHubSkillset

_MAX_WORKFLOW_QUICK_PROMPTS = 6
_MAX_TASK_EXAMPLES = 6
_STEP_HEADING_RE = re.compile(r"^##\s*步骤\s*(\d+)\s*[：:]\s*(.+?)\s*$", re.MULTILINE)
_QUICK_PROMPT_COLORS = (
    "#e8f4ff",
    "#fef3c7",
    "#dcfce7",
    "#f1f5f9",
    "#fff1f2",
    "#eef2ff",
    "#ecfeff",
    "#f0fdf4",
    "#faf5ff",
)
_CJK_RE = re.compile(r"[\u3400-\u9fff]")
_TASK_EXAMPLE_SCHEDULES = (
    ("每天「09:00」", "Every day at 09:00"),
    ("每个工作日「18:00」", "Every weekday at 18:00"),
    ("每周一「10:00」", "Every Monday at 10:00"),
    ("每周五「17:00」", "Every Friday at 17:00"),
    ("每天「08:00」", "Every day at 08:00"),
    ("每月 1 日「09:30」", "On the 1st of each month at 09:30"),
)


def _expert_label_zh(item: SkillHubSkillset) -> str:
    name = (item.display_name or item.slug).strip()
    if not name:
        return "专家"
    return name if name.endswith("专家") else f"{name}专家"


def _expert_label_en(item: SkillHubSkillset) -> str:
    name = (item.display_name_en or _title_from_slug(item.slug) or item.slug).strip()
    if not name:
        return "Expert"
    return name if name.lower().endswith("expert") else f"{name} Expert"


def _expert_summary_en(item: SkillHubSkillset, name_en: str) -> str:
    return item.summary_en.strip() if item.summary_en.strip() else f"Expert workflow for {name_en}."


def _looks_chinese(text: str) -> bool:
    return bool(_CJK_RE.search(text))


def _capability_welcome_line(
    summary: str,
    *,
    fallback: str,
    max_chars: int,
    require_chinese: bool | None = None,
) -> str:
    """One complete capability line for the chat welcome subtitle.

    Never truncates with an ellipsis. If the summary cannot fit as one full
    sentence, fall back to a short complete line instead.
    """
    cleaned = " ".join((summary or "").split())
    if require_chinese is True and cleaned and not _looks_chinese(cleaned):
        cleaned = ""
    if require_chinese is False and cleaned and _looks_chinese(cleaned):
        cleaned = ""
    if cleaned:
        for sep in ("。", "！", "？", ".", "!", "?"):
            idx = cleaned.find(sep)
            if idx >= 6:
                cleaned = cleaned[:idx].strip()
                break
        if 6 <= len(cleaned) <= max_chars:
            return cleaned
    fb = " ".join((fallback or "").split())
    return fb if fb else fallback


def _title_from_slug(slug: str) -> str:
    words = [word for word in re.split(r"[-_.\s]+", slug.strip()) if word]
    return " ".join(word[:1].upper() + word[1:] for word in words)


def _default_quick_prompts(item: SkillHubSkillset) -> list[dict[str, Any]]:
    name_zh = _expert_label_zh(item)
    name_en = _expert_label_en(item)
    cards = [
        (
            "开始处理任务",
            "Start a task",
            "描述目标与上下文，马上开始",
            "Describe the goal and start now",
            f"请作为「{name_zh}」，帮我完成以下任务：\n我的情况/目标/材料是：\n",
            f"As the {name_en}, help me complete this task:\nMy context, goals, or materials are:\n",
            "zap",
        ),
        (
            "先制定计划",
            "Make a plan",
            "先拆步骤、材料与交付物",
            "Break down steps and deliverables",
            f"请根据「{name_zh}」工作流，先制定执行计划：\n我的情况/目标/材料是：\n",
            f"Using the {name_en} workflow, first create a plan:\nMy context, goals, or materials are:\n",
            "list-todo",
        ),
        (
            "分析现状",
            "Analyze status",
            "梳理问题、风险与优先级",
            "Review issues, risks, and priorities",
            f"请作为「{name_zh}」，帮我分析当前情况：\n我的情况/目标/材料是：\n",
            f"As the {name_en}, analyze the current situation:\nMy context, goals, or materials are:\n",
            "activity",
        ),
        (
            "产出结果",
            "Produce result",
            "直接生成可交付成果",
            "Generate a ready-to-use deliverable",
            f"请作为「{name_zh}」，直接给出可交付结果：\n我的情况/目标/材料是：\n",
            f"As the {name_en}, produce a ready deliverable:\nMy context, goals, or materials are:\n",
            "presentation",
        ),
        (
            "优化修改",
            "Refine output",
            "基于反馈迭代改进",
            "Iterate based on feedback",
            f"请作为「{name_zh}」，帮我优化下面内容：\n我的情况/目标/材料是：\n",
            f"As the {name_en}, refine the following content:\nMy context, goals, or materials are:\n",
            "sparkles",
        ),
        (
            "答疑澄清",
            "Ask & clarify",
            "先问清关键细节再继续",
            "Clarify key details before continuing",
            f"请作为「{name_zh}」，先向我确认关键信息：\n我的情况/目标/材料是：\n",
            f"As the {name_en}, first clarify the key details:\nMy context, goals, or materials are:\n",
            "message-square",
        ),
    ]
    return [
        {
            "title": {"zh": title_zh, "en": title_en},
            "description": {"zh": desc_zh, "en": desc_en},
            "prompt": {"zh": prompt_zh, "en": prompt_en},
            "color": _QUICK_PROMPT_COLORS[idx % len(_QUICK_PROMPT_COLORS)],
            "icon_name": icon,
        }
        for idx, (
            title_zh,
            title_en,
            desc_zh,
            desc_en,
            prompt_zh,
            prompt_en,
            icon,
        ) in enumerate(cards)
    ]


def quick_prompts_for_skillset(
    item: SkillHubSkillset,
    workflow_prompt: str | None = None,
) -> list[dict[str, Any]]:
    prompts = _workflow_quick_prompts(item, workflow_prompt or item.content)
    return _ensure_min_quick_prompts(item, prompts)


def task_examples_for_skillset(
    item: SkillHubSkillset,
    workflow_prompt: str | None = None,
) -> dict[str, list[str]]:
    """Scheduled-task starter prompts for the tasks-page empty state."""
    generated = _workflow_task_examples(item, workflow_prompt or item.content)
    defaults = default_task_examples(_expert_label_zh(item), _expert_label_en(item))
    return snap_task_examples(
        list(generated["zh"]),
        list(generated["en"]),
        fillers_zh=defaults["zh"],
        fillers_en=defaults["en"],
    )


def _workflow_task_examples(
    item: SkillHubSkillset,
    workflow_prompt: str,
) -> dict[str, list[str]]:
    steps = _workflow_steps(workflow_prompt)
    zh: list[str] = []
    en: list[str] = []
    for idx, step in enumerate(steps[:_MAX_TASK_EXAMPLES]):
        title = _clip_text(step["title"], 16)
        if not title:
            continue
        zh_sched, en_sched = _TASK_EXAMPLE_SCHEDULES[idx % len(_TASK_EXAMPLE_SCHEDULES)]
        enable_zh = "，任务创建后立即启用" if not zh else ""
        enable_en = " — enable immediately" if not en else ""
        zh.append(f"{zh_sched}帮我完成「{title}」并把结果发给我{enable_zh}")
        en.append(
            f"{en_sched}, help me complete “{_english_step_title(title, idx)}” "
            f"and send the result{enable_en}"
        )
    return {"zh": zh, "en": en}


def _ensure_min_quick_prompts(
    item: SkillHubSkillset,
    prompts: list[dict[str, Any]],
) -> list[dict[str, Any]]:
    """Pad with default entry cards so each expert exposes at least six starters."""
    out = list(prompts[:_MAX_WORKFLOW_QUICK_PROMPTS])
    if len(out) >= _MAX_WORKFLOW_QUICK_PROMPTS:
        return out
    seen = {
        (
            str((p.get("title") or {}).get("zh") or "").strip(),
            str((p.get("title") or {}).get("en") or "").strip(),
        )
        for p in out
    }
    for filler in _default_quick_prompts(item):
        if len(out) >= _MAX_WORKFLOW_QUICK_PROMPTS:
            break
        key = (
            str((filler.get("title") or {}).get("zh") or "").strip(),
            str((filler.get("title") or {}).get("en") or "").strip(),
        )
        if key in seen:
            continue
        seen.add(key)
        out.append(filler)
    return out


def _workflow_quick_prompts(
    item: SkillHubSkillset,
    workflow_prompt: str,
) -> list[dict[str, Any]]:
    steps = _workflow_steps(workflow_prompt)
    if not steps:
        return []
    name_zh = _expert_label_zh(item)
    name_en = _expert_label_en(item)
    prompts: list[dict[str, Any]] = []
    for idx, step in enumerate(steps[:_MAX_WORKFLOW_QUICK_PROMPTS]):
        title = _clip_text(step["title"], 16)
        description = _clip_text(_step_description(step["section"]), 28)
        if not description:
            description = f"完成「{title}」"
        prompts.append(
            {
                "title": {
                    "zh": title,
                    "en": _english_step_title(title, idx),
                },
                "description": {
                    "zh": description,
                    "en": _clip_text(
                        _english_step_description(step["section"], idx),
                        40,
                    ),
                },
                "prompt": {
                    "zh": _workflow_prompt_zh(name_zh, step),
                    "en": _workflow_prompt_en(name_en, idx, step),
                },
                "color": _QUICK_PROMPT_COLORS[idx % len(_QUICK_PROMPT_COLORS)],
                "icon_name": _quick_prompt_icon(step["title"], step["section"], idx),
            }
        )
    return prompts


def _workflow_steps(workflow_prompt: str) -> list[dict[str, str]]:
    matches = list(_STEP_HEADING_RE.finditer(workflow_prompt or ""))
    steps: list[dict[str, str]] = []
    for idx, match in enumerate(matches):
        section_start = match.end()
        section_end = matches[idx + 1].start() if idx + 1 < len(matches) else len(workflow_prompt)
        raw_title = match.group(2).strip()
        title = _clean_step_title(raw_title)
        if not title:
            continue
        steps.append(
            {
                "number": match.group(1),
                "title": title,
                "section": workflow_prompt[section_start:section_end].strip(),
            }
        )
    return steps


def _clean_step_title(raw: str) -> str:
    text = re.sub(r"[（(][^）)]*层[）)]", "", raw).strip()
    return text.strip(" ：:-")


def _workflow_prompt_zh(name_zh: str, step: dict[str, str]) -> str:
    title = _clip_text(step["title"], 24)
    return f"请作为「{name_zh}」，帮我完成「{title}」。\n我的情况/目标/材料是：\n"


def _workflow_prompt_en(
    name_en: str,
    idx: int,
    step: dict[str, str],
) -> str:
    title_en = _english_step_title(step["title"], idx)
    return f"As the {name_en}, help me with: {title_en}.\nMy context, goals, or materials are:\n"


def _english_step_title(title: str, idx: int) -> str:
    """Use the source title when it is already English; otherwise a neutral step label."""
    clean = _clip_text(title, 24)
    if clean and not re.search(r"[\u3400-\u9fff]", clean):
        return clean
    return f"Workflow step {idx + 1}"


def _english_step_description(section: str, idx: int) -> str:
    output = _step_output_target(section)
    if output and not re.search(r"[\u3400-\u9fff]", output):
        return output
    return "Share context for a ready result"


def _step_description(section: str) -> str:
    output = _step_output_target(section)
    if output:
        return _normalize_output_line(output)
    for line in section.splitlines():
        text = _clean_markdown_line(line)
        if not text:
            continue
        if text.startswith("- "):
            return text[2:].strip().rstrip("。")
    return ""


def _step_output_target(section: str) -> str:
    for line in section.splitlines():
        text = _clean_markdown_line(line)
        if not text:
            continue
        if text.startswith("输出物"):
            return _normalize_output_target(text.removeprefix("输出物"))
        if text.startswith("输出"):
            return _normalize_output_target(text.removeprefix("输出"))
    return ""


def _clean_markdown_line(line: str) -> str:
    text = line.strip()
    text = re.sub(r"^\s*[-*]\s+", "- ", text)
    text = text.replace("**", "").replace("`", "")
    return text.strip()


def _normalize_output_target(text: str) -> str:
    text = text.strip(" ：:。")
    if text.startswith("：") or text.startswith(":"):
        text = text[1:].strip()
    return text.rstrip("。")


def _normalize_output_line(text: str) -> str:
    target = _normalize_output_target(text)
    if not target:
        return ""
    if target.startswith(("生成", "输出", "给出", "形成", "交付")):
        return target.rstrip("。")
    return f"生成{target}".rstrip("。")


def _clip_text(text: str, max_chars: int) -> str:
    clean = re.sub(r"\s+", " ", text).strip()
    if len(clean) <= max_chars:
        return clean
    return clean[: max_chars - 1].rstrip() + "…"


def _quick_prompt_icon(title: str, section: str, idx: int) -> str:
    text = f"{title}\n{section}"
    keyword_icons = [
        (("巡检", "健康", "诊断", "异常", "日志", "监控", "分析"), "activity"),
        (("评分", "指标", "数据", "统计", "预算", "投研", "经营", "趋势"), "trending-up"),
        (("修复", "调试", "排查", "配置", "风险"), "wrench"),
        (("云", "实例", "OS", "服务器", "集群", "节点"), "server"),
        (("代码", "测试", "脚本", "命令", "自动化"), "terminal"),
        (("视频", "分镜", "镜头", "画面", "剪辑", "脚本"), "video"),
        (("合同", "文书", "报告", "纪要", "简历", "法条"), "file-text"),
        (("检索", "搜索", "法规", "跨境", "市场"), "globe"),
        (("计划", "方案", "策略", "SOP", "流程", "清单"), "list-todo"),
        (("输出", "生成", "导出", "PPT", "PDF", "交付"), "presentation"),
    ]
    for keywords, icon in keyword_icons:
        if any(k in text for k in keywords):
            return icon
    return [
        "zap",
        "list-todo",
        "activity",
        "file-text",
        "presentation",
        "sparkles",
        "message-square",
        "book-open",
        "globe",
    ][idx % 9]
