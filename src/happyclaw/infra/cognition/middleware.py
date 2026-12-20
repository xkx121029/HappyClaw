"""Per-turn injection of recalled lessons, knowledge and causal risks.

The cognitive layer is only useful if the model actually sees it. Tools let the
model ask, but a model that does not know what it does not know will not ask.
This middleware appends a compact, evidence-labelled brief to the system message
on the *first* model call of a turn — after that the conversation already
carries it, and re-injecting would only burn tokens.

The brief leads with the plan the agent was in the middle of — an open plan is
the strongest signal of what this turn should continue — then causal risks:
patterns the system learned from its own failed turns, so the model avoids them
instead of rediscovering them, and finally the reasoning gaps that overlap this
task, so the model asks for the missing premise instead of guessing it.

The brief is appended at the end of the system message so the stable prefix
stays byte-identical and provider prompt caching keeps working.

Set ``HAPPYCLAW_COGNITION_CONTEXT=0`` to disable the injection.
"""

from __future__ import annotations

import os
from collections.abc import Awaitable, Callable
from typing import Any

from langchain.agents.middleware import AgentMiddleware, ModelRequest, ModelResponse
from langchain_core.messages import HumanMessage, SystemMessage

from happyclaw.infra.cognition.service import CognitionService
from happyclaw.infra.cognition.vectors import jaccard, tokenize
from happyclaw.infra.utils.paths import PathLayout

_SWITCH = "HAPPYCLAW_COGNITION_CONTEXT"
_FALSY = frozenset({"0", "false", "off", "no"})


def cognition_context_enabled() -> bool:
    """Whether recalled context is injected into the system message."""
    return os.environ.get(_SWITCH, "").strip().lower() not in _FALSY


def _content_text(content: Any) -> str:
    if isinstance(content, str):
        return content
    if not isinstance(content, list):
        return ""
    parts: list[str] = []
    for block in content:
        if isinstance(block, str):
            parts.append(block)
        elif isinstance(block, dict) and block.get("type") in (None, "text"):
            parts.append(str(block.get("text") or ""))
    return "".join(parts)


def last_human_text(messages: list[Any]) -> str:
    """Text of the newest human message, or ``""`` when there is none."""
    for message in reversed(messages):
        if isinstance(message, HumanMessage):
            return _content_text(message.content).strip()
    return ""


def is_first_model_call(messages: list[Any]) -> bool:
    """True when the newest message is the user's request, not a tool result."""
    return bool(messages) and isinstance(messages[-1], HumanMessage)


class CognitionContextMiddleware(AgentMiddleware[Any, Any]):
    """Append recalled lessons and knowledge to the first model call of a turn."""

    def __init__(
        self,
        *,
        paths: PathLayout,
        agent_id: str,
        max_lessons: int = 3,
        max_atoms: int = 3,
        max_gaps: int = 1,
        max_chars: int = 600,
    ) -> None:
        super().__init__()
        self._paths = paths
        self._agent_id = agent_id
        self._max_lessons = max(int(max_lessons), 0)
        self._max_atoms = max(int(max_atoms), 0)
        self._max_gaps = max(int(max_gaps), 0)
        self._max_chars = max(int(max_chars), 0)

    def brief(self, task: str) -> str:
        """Render the cognitive brief for *task*; ``""`` when nothing is known."""
        cleaned = (task or "").strip()
        if not cleaned:
            return ""
        service = CognitionService(self._paths)
        transfer = service.transfer(cleaned, k=self._max_lessons)
        atoms = service.relevant_knowledge(cleaned, limit=self._max_atoms)
        risks = service.causal_journal.risks(limit=2)
        plans = service.open_plans(limit=2)
        # Only gaps about this task: the book is agent-wide, and an unrelated
        # gap would be noise the model cannot act on.
        gaps = [
            gap
            for gap in service.questions.open(limit=5)
            if jaccard(tokenize(cleaned), tokenize(gap.goal)) > 0
        ][: self._max_gaps]
        lines: list[str] = []
        if plans:
            # Continuity first: a plan that is still open is what the agent was
            # in the middle of, and the next step is the most actionable fact.
            lines.append("未完成的计划：")
            for stored in plans:
                next_step = stored.progress.next_step if stored.progress else None
                step = next_step or (stored.plan.steps[0].id if stored.plan.steps else "")
                lines.append(f"- {stored.plan.task}（下一步：{step}）")
        if risks:
            # Warnings go first: they must survive the character cap, and a
            # pattern that keeps failing matters more than a suggestion.
            lines.append("风险提示：")
            lines.extend(
                f"- 「{edge.cause}」之后任务失败"
                f"（强度 {edge.strength:.2f}，{edge.observations} 次观测）"
                for edge in risks
            )
        if gaps:
            # A gap is a blocked conclusion: naming the missing premise turns
            # "I don't know" into a question the model can actually ask.
            lines.append("推理缺口：")
            lines.extend(
                f"- 要推出「{gap.goal}」还缺前提 "
                + "、".join(f"「{item}」" for item in gap.missing)
                + "——先向用户追问或补上事实，再下结论"
                for gap in gaps
            )
        if transfer.lessons:
            lines.append("可复用经验：")
            lines.extend(f"- {lesson}" for lesson in transfer.lessons[: self._max_lessons])
        if atoms:
            lines.append("相关知识：")
            lines.extend(
                f"- {atom.statement}（置信度 {atom.confidence:.2f}）"
                for atom in atoms[: self._max_atoms]
            )
        if not lines:
            return ""
        body = "\n".join(lines)
        if self._max_chars:
            body = body[: self._max_chars]
        return f"## 认知上下文（自动召回，供参考）\n{body}"

    def _with_brief(self, request: ModelRequest[Any]) -> ModelRequest[Any]:
        if not cognition_context_enabled():
            return request
        messages = list(request.messages or [])
        if not is_first_model_call(messages):
            return request
        try:
            brief = self.brief(last_human_text(messages))
        except Exception:  # noqa: BLE001 - recall must never fail a turn
            return request
        if not brief:
            return request
        if request.system_message is not None:
            base = request.system_message.content
            content = f"{base}\n\n{brief}" if base else brief
            # Keep any provider-specific kwargs (cache_control, ids) intact.
            system = request.system_message.model_copy(update={"content": content})
        else:
            system = SystemMessage(content=brief)
        return request.override(system_message=system)

    def wrap_model_call(
        self,
        request: ModelRequest[Any],
        handler: Callable[[ModelRequest[Any]], ModelResponse[Any]],
    ) -> ModelResponse[Any]:
        return handler(self._with_brief(request))

    async def awrap_model_call(
        self,
        request: ModelRequest[Any],
        handler: Callable[[ModelRequest[Any]], Awaitable[ModelResponse[Any]]],
    ) -> ModelResponse[Any]:
        return await handler(self._with_brief(request))


__all__ = [
    "CognitionContextMiddleware",
    "cognition_context_enabled",
    "is_first_model_call",
    "last_human_text",
]
