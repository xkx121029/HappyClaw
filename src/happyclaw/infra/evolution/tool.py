"""Built-in agent tool that files a self-evolution proposal.

The tool only records a proposal and runs the deterministic gate. It never
writes the target file: applying a proposal stays an explicit user action in the
dashboard, so an agent cannot silently rewrite its own persona or skills.
"""

from __future__ import annotations

import json
from typing import Annotated, Any

from langchain_core.tools import StructuredTool
from pydantic import Field

from happyclaw.infra.errors import HappyClawError
from happyclaw.infra.evolution.service import EvolutionService
from happyclaw.infra.utils.paths import PathLayout

EVOLUTION_TOOL = "evolution_propose"

_DESCRIPTION = (
    "File a self-improvement proposal for your own workspace files. Use it after "
    "a task reveals a repeatable mistake or a missing rule: propose the full new "
    "body of SOUL.md, AGENTS.md, MEMORY.md, USER.md, or a skill file "
    "(skills/<name>/SKILL.md). The proposal is gated and shown to the user, who "
    "decides whether to apply it. This tool never edits files itself."
)


def build_evolution_tool(*, paths: PathLayout, agent_id: str) -> StructuredTool:
    """Bind ``evolution_propose`` to one expert workspace."""

    def evolution_propose(
        kind: Annotated[
            str,
            Field(description="One of: soul, agents, memory, skill."),
        ],
        target_path: Annotated[
            str,
            Field(description="Workspace-relative file, e.g. 'SOUL.md' or 'skills/x/SKILL.md'."),
        ],
        title: Annotated[str, Field(description="Short summary of the change.")],
        rationale: Annotated[
            str,
            Field(description="Why this change helps, ideally citing the failed task."),
        ],
        content: Annotated[str, Field(description="The complete new file body.")],
        evidence: Annotated[
            str,
            Field(default="", description="Optional free-form evidence or signal summary."),
        ] = "",
    ) -> str:
        service = EvolutionService(paths=paths)
        try:
            proposal = service.create_proposal(
                agent_id=agent_id,
                kind=kind,
                target_path=target_path,
                title=title,
                rationale=rationale,
                content=content,
                evidence={"note": evidence} if evidence.strip() else {},
            )
        except HappyClawError as exc:
            return json.dumps(
                {"status": "error", "code": exc.code.value, "error": exc.message},
                ensure_ascii=False,
            )
        payload: dict[str, Any] = {
            "status": "ok",
            "proposal_id": proposal.id,
            "proposal_status": proposal.status,
            "gate": proposal.gate.to_dict(),
            "next_step": "用户在「设置 → 高级设置 → 自迭代」确认后才会写入文件",
        }
        return json.dumps(payload, ensure_ascii=False)

    return StructuredTool.from_function(
        func=evolution_propose,
        name=EVOLUTION_TOOL,
        description=_DESCRIPTION,
    )


__all__ = ["EVOLUTION_TOOL", "build_evolution_tool"]
