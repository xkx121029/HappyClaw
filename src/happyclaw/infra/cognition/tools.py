"""Built-in agent tools for the cognitive layer.

Seven tools keep the layer usable inside a conversation instead of only through
HTTP:

* ``cognition_perceive`` — fuse the conversation's attachments into premises.
* ``cognition_plan`` — build an evidence-backed multi-step plan.
* ``cognition_recall`` — pull reusable lessons from similar finished tasks plus
  the active knowledge atoms that overlap the current task.
* ``cognition_reason`` — run explicit rule reasoning and return the full chain,
  so the model can cite why a conclusion follows instead of guessing.
* ``cognition_gaps`` — list the gaps the layer still has, so the model asks for
  the missing premises instead of guessing them.
* ``cognition_remember`` — store the finished task, its outcome and lessons for
  later cross-task transfer.
* ``cognition_causal`` — intervention / counterfactual / risk queries.
"""

from __future__ import annotations

import json
from typing import Annotated, Any

from langchain_core.tools import StructuredTool
from pydantic import Field

from happyclaw.infra.agents.session_scope import current_session_scope
from happyclaw.infra.cognition.ingest import percepts_from_message_json
from happyclaw.infra.cognition.reasoning import Rule
from happyclaw.infra.cognition.service import CognitionService
from happyclaw.infra.utils.paths import PathLayout

COGNITION_RECALL_TOOL = "cognition_recall"
COGNITION_REASON_TOOL = "cognition_reason"
COGNITION_REMEMBER_TOOL = "cognition_remember"
COGNITION_CAUSAL_TOOL = "cognition_causal"
COGNITION_PERCEIVE_TOOL = "cognition_perceive"
COGNITION_PLAN_TOOL = "cognition_plan"
COGNITION_GAPS_TOOL = "cognition_gaps"

_RECALL_DESCRIPTION = (
    "Recall lessons from similar tasks you finished before, plus relevant "
    "knowledge the system induced from earlier documents. Call it at the start "
    "of a non-trivial task to reuse what already worked. Read-only."
)

_REASON_DESCRIPTION = (
    "Run explicit logical reasoning over facts and if-then rules. Every premise "
    "must be stated as a fact; the tool returns the derivation chain with rule "
    "ids, confidence and a human-readable explanation. When the goal cannot be "
    "proven, `gaps` lists the premises that are still missing (and why), so you "
    "can ask for them instead of guessing. Pass use_causal=true to also use "
    "rules induced from the causal journal. Use it when the answer depends on "
    "multi-step deduction or when the user asks why."
)

_REMEMBER_DESCRIPTION = (
    "After finishing a task, store the task, outcome and the lessons that should "
    "transfer to similar future tasks. Write one concise lesson per entry."
)

_CAUSAL_DESCRIPTION = (
    "Build a cause→effect graph from time-ordered observations and answer what "
    "an intervention would affect, whether one event supports another "
    "(counterfactual: also says whether the cause was necessary or just one "
    "route), which chain best explains an effect (explain), or which "
    "causes keep preceding failure (risks). Edge strength combines temporal "
    "consistency with conditional frequency. Pass use_journal=true to use the "
    "associations accumulated from finished turns instead of supplying "
    "observations. The graph only holds for the observations given."
)

_PERCEIVE_DESCRIPTION = (
    "Read the recent messages of this conversation and fuse their text, images, "
    "audio, video and files into one unified context with cross-modal links. "
    "Returns `facts` — ready-to-use premises such as "
    "「内存」同时出现在 text 与 image — that can be passed straight to "
    "cognition_reason or cognition_plan. Use it when the user refers to "
    "attachments or when several modalities must be understood together. "
    "Read-only."
)

_PLAN_DESCRIPTION = (
    "Build an ordered, evidence-backed plan for a multi-step task: it recalls "
    "similar lessons, grounds on induced knowledge, reuses the procedure of a "
    "finished similar plan, optionally verifies a reasoning chain, then emits "
    "execute/record steps with dependencies and confidence. Use it before long "
    "or risky tasks."
)

_GAPS_DESCRIPTION = (
    "List the reasoning gaps this expert still has: goals it could not prove "
    "plus the premises those goals are missing, with how many times each gap has "
    "been asked. Use it at the start of a task — or when an answer felt "
    "under-supported — to ask the user for the missing facts instead of "
    "guessing, then call cognition_reason again with them. Read-only."
)


def build_cognition_tools(
    *,
    paths: PathLayout,
    agent_id: str,
    thread_messages: Any | None = None,
) -> list[StructuredTool]:
    """Bind the cognitive layer to one expert."""

    service = CognitionService(paths)

    def cognition_perceive(
        limit: Annotated[
            int,
            Field(default=10, description="How many recent messages to read.", ge=1, le=50),
        ] = 10,
    ) -> str:
        if thread_messages is None:
            return json.dumps(
                {"status": "error", "error": "当前运行环境没有会话消息仓库"},
                ensure_ascii=False,
            )
        try:
            scope = current_session_scope(tool=COGNITION_PERCEIVE_TOOL)
            if not scope.thread_id:
                return json.dumps(
                    {"status": "error", "error": "当前回合没有 thread_id，无法读取附件"},
                    ensure_ascii=False,
                )
            head = thread_messages.head(scope.thread_id)
            rows = thread_messages.range_rows(scope.thread_id, max(0, head - limit), head)
            percepts = []
            for row in rows:
                percepts.extend(
                    percepts_from_message_json(
                        row.message_json,
                        message_id=row.message_id or str(row.seq),
                    )
                )
            context = service.ingest(percepts)
        except Exception as exc:  # noqa: BLE001 - tools return errors as text
            return json.dumps({"status": "error", "error": str(exc)}, ensure_ascii=False)
        return json.dumps(
            {
                "status": "ok",
                "percepts": len(context.percepts),
                "coverage": context.coverage,
                "confidence": round(context.confidence, 4),
                "text": context.text[:1200],
                "links": [link.to_dict() for link in context.links],
                # Ready-to-use premises: pass these straight to cognition_reason
                # or cognition_plan instead of restating the association.
                "facts": list(context.facts),
                # Modalities that disagree about the same measurement; surface
                # them instead of silently picking one value.
                "conflicts": [conflict.to_dict() for conflict in context.conflicts],
            },
            ensure_ascii=False,
        )

    def cognition_plan(
        task: Annotated[str, Field(description="The multi-step task to plan.")],
        goal: Annotated[
            str,
            Field(default="", description="Optional statement to verify before executing."),
        ] = "",
        facts: Annotated[
            list[str] | None,
            Field(description="Known facts for the optional verification."),
        ] = None,
        rules: Annotated[
            list[dict[str, Any]] | None,
            Field(
                description="Rules: {id, premises, conclusion, confidence?, explanation?}.",
            ),
        ] = None,
    ) -> str:
        try:
            parsed = [
                Rule.of(
                    str(item.get("id") or f"r{index}"),
                    [str(premise) for premise in item.get("premises") or []],
                    str(item.get("conclusion") or ""),
                    float(item.get("confidence", 1.0)),
                    str(item.get("explanation") or ""),
                )
                for index, item in enumerate(rules or [], start=1)
                if isinstance(item, dict) and item.get("premises") and item.get("conclusion")
            ]
            plan = service.plan(
                task,
                facts=facts or [],
                rules=parsed,
                goal=goal or None,
                agent_id=agent_id,
            )
        except Exception as exc:  # noqa: BLE001 - tools return errors as text
            return json.dumps({"status": "error", "error": str(exc)}, ensure_ascii=False)
        return json.dumps({"status": "ok", **plan.to_dict()}, ensure_ascii=False)

    def cognition_recall(
        task: Annotated[str, Field(description="The task you are about to do.")],
        k: Annotated[
            int,
            Field(default=5, description="Max past tasks to consult.", ge=1, le=20),
        ] = 5,
    ) -> str:
        try:
            # ``service.transfer`` applies lesson feedback, so retired advice is
            # never offered to the model.
            plan = service.transfer(task, k=k)
            knowledge = service.relevant_knowledge(task, limit=5)
        except Exception as exc:  # noqa: BLE001 - tools return errors as text
            return json.dumps({"status": "error", "error": str(exc)}, ensure_ascii=False)
        payload: dict[str, Any] = {
            "status": "ok",
            "lessons": list(plan.lessons),
            "confidence": round(plan.confidence, 4),
            "source_episodes": list(plan.sources),
            "knowledge": [atom.statement for atom in knowledge],
        }
        if not plan.lessons and not knowledge:
            payload["note"] = "没有相似历史经验或相关知识"
        return json.dumps(payload, ensure_ascii=False)

    def cognition_reason(
        facts: Annotated[list[str], Field(description="Known facts as short statements.")],
        rules: Annotated[
            list[dict[str, Any]],
            Field(
                description=(
                    "Rules: {id, premises:[fact...], conclusion, confidence?, explanation?}. "
                    "A rule fires only when every premise is a known fact."
                )
            ),
        ],
        goal: Annotated[str, Field(description="The statement to prove or disprove.")],
        use_causal: Annotated[
            bool,
            Field(
                default=False,
                description=(
                    "Also use if-then rules induced from the causal journal, so "
                    "associations learned from finished turns can fire."
                ),
            ),
        ] = False,
    ) -> str:
        try:
            parsed = [
                Rule.of(
                    str(item.get("id") or f"r{index}"),
                    [str(premise) for premise in item.get("premises") or []],
                    str(item.get("conclusion") or ""),
                    float(item.get("confidence", 1.0)),
                    str(item.get("explanation") or ""),
                )
                for index, item in enumerate(rules, start=1)
                if isinstance(item, dict) and item.get("premises") and item.get("conclusion")
            ]
            result = service.think(
                goal,
                facts=facts,
                rules=parsed,
                goal=goal,
                use_memory=False,
                use_knowledge=False,
                use_causal=use_causal,
                agent_id=agent_id,
            )
        except Exception as exc:  # noqa: BLE001 - tools return errors as text
            return json.dumps({"status": "error", "error": str(exc)}, ensure_ascii=False)
        return json.dumps(
            {
                "status": "ok",
                "answer": result.answer,
                "chain": result.chain,
                "confidence": round(result.confidence, 4),
                "warnings": list(result.warnings),
                "gaps": list(result.gaps),
            },
            ensure_ascii=False,
        )

    def cognition_gaps(
        limit: Annotated[
            int,
            Field(default=5, description="How many open gaps to return.", ge=1, le=20),
        ] = 5,
    ) -> str:
        try:
            open_items = service.questions.open(limit=limit)
            stats = service.questions.stats()
        except Exception as exc:  # noqa: BLE001 - tools return errors as text
            return json.dumps({"status": "error", "error": str(exc)}, ensure_ascii=False)
        return json.dumps(
            {
                "status": "ok",
                "stats": stats,
                "open": [item.to_dict() for item in open_items],
                "hint": "这些是此前推理缺的前提：向用户追问，或把它们作为 facts 传给 cognition_reason。",
            },
            ensure_ascii=False,
        )

    def cognition_remember(
        task: Annotated[str, Field(description="What the task was.")],
        outcome: Annotated[str, Field(description="What happened / what was produced.")],
        lessons: Annotated[
            list[str],
            Field(description="Reusable lessons for similar future tasks."),
        ],
        success: Annotated[
            bool,
            Field(default=True, description="Whether the task succeeded."),
        ] = True,
    ) -> str:
        try:
            episode = service.remember(
                task=task,
                outcome=outcome,
                lessons=lessons,
                success=success,
                agent_id=agent_id,
            )
        except Exception as exc:  # noqa: BLE001 - tools return errors as text
            return json.dumps({"status": "error", "error": str(exc)}, ensure_ascii=False)
        return json.dumps(
            {"status": "ok", "episode_id": episode.id, "lessons": list(episode.lessons)},
            ensure_ascii=False,
        )

    def cognition_causal(
        cause: Annotated[str, Field(description="The intervention / source event.")],
        observations: Annotated[
            list[dict[str, Any]] | None,
            Field(
                description=(
                    "Observations: {cause, effect, cause_ts?, effect_ts?}. "
                    "Timestamps make temporal precedence explicit. "
                    "Ignored when use_journal is true."
                ),
            ),
        ] = None,
        query: Annotated[
            str,
            Field(
                default="effects",
                description="effects | intervene | counterfactual | explain | risks",
            ),
        ] = "effects",
        effect: Annotated[
            str,
            Field(
                default="",
                description=(
                    "Target effect for counterfactual / explain. For explain, "
                    "the strongest cause→…→effect chain is returned."
                ),
            ),
        ] = "",
        min_support: Annotated[
            int,
            Field(default=2, description="Minimum observations before an edge counts.", ge=1),
        ] = 2,
        use_journal: Annotated[
            bool,
            Field(
                default=False,
                description=(
                    "Use the cause→effect pairs accumulated from finished turns "
                    "instead of the observations list."
                ),
            ),
        ] = False,
    ) -> str:
        try:
            if use_journal:
                result = service.causal_from_journal(
                    cause=cause,
                    query=query,
                    effect=effect or None,
                    min_support=min_support,
                )
            else:
                result = service.causal(
                    observations or [],
                    cause=cause,
                    query=query,
                    effect=effect or None,
                    min_support=min_support,
                )
        except Exception as exc:  # noqa: BLE001 - tools return errors as text
            return json.dumps({"status": "error", "error": str(exc)}, ensure_ascii=False)
        return json.dumps({"status": "ok", **result}, ensure_ascii=False)

    return [
        StructuredTool.from_function(
            func=cognition_perceive,
            name=COGNITION_PERCEIVE_TOOL,
            description=_PERCEIVE_DESCRIPTION,
        ),
        StructuredTool.from_function(
            func=cognition_plan,
            name=COGNITION_PLAN_TOOL,
            description=_PLAN_DESCRIPTION,
        ),
        StructuredTool.from_function(
            func=cognition_recall,
            name=COGNITION_RECALL_TOOL,
            description=_RECALL_DESCRIPTION,
        ),
        StructuredTool.from_function(
            func=cognition_reason,
            name=COGNITION_REASON_TOOL,
            description=_REASON_DESCRIPTION,
        ),
        StructuredTool.from_function(
            func=cognition_gaps,
            name=COGNITION_GAPS_TOOL,
            description=_GAPS_DESCRIPTION,
        ),
        StructuredTool.from_function(
            func=cognition_remember,
            name=COGNITION_REMEMBER_TOOL,
            description=_REMEMBER_DESCRIPTION,
        ),
        StructuredTool.from_function(
            func=cognition_causal,
            name=COGNITION_CAUSAL_TOOL,
            description=_CAUSAL_DESCRIPTION,
        ),
    ]


__all__ = [
    "COGNITION_CAUSAL_TOOL",
    "COGNITION_GAPS_TOOL",
    "COGNITION_PERCEIVE_TOOL",
    "COGNITION_PLAN_TOOL",
    "COGNITION_RECALL_TOOL",
    "COGNITION_REASON_TOOL",
    "COGNITION_REMEMBER_TOOL",
    "build_cognition_tools",
]
