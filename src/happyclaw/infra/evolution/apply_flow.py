"""Apply a proposal with pre/post evaluation and automatic rollback.

The service stays synchronous; evaluation is async, so the orchestration lives
here and is shared by the HTTP router and the self-execution loop.
"""

from __future__ import annotations

import logging
from collections.abc import Callable
from typing import Any

from happyclaw.infra.errors import ErrorCode, HappyClawError
from happyclaw.infra.evolution.eval.compare import compare
from happyclaw.infra.evolution.eval.golden import GoldenTask
from happyclaw.infra.evolution.eval.metrics import EvalStore
from happyclaw.infra.evolution.eval.runner import EvalRunner
from happyclaw.infra.evolution.models import Proposal
from happyclaw.infra.evolution.service import EvolutionService

logger = logging.getLogger(__name__)

AuditFn = Callable[..., None]


def _audit(audit: AuditFn | None, action: str, proposal: Proposal, payload: dict[str, Any]) -> None:
    if audit is None:
        return
    try:
        audit(action=action, target=proposal.id, payload=payload)
    except Exception:  # pragma: no cover - auditing must never break the flow
        logger.exception("evolution audit failed: %s", action)


async def apply_with_eval(
    *,
    service: EvolutionService,
    proposal_id: str,
    force: bool = False,
    eval_runner: EvalRunner | None = None,
    eval_store: EvalStore | None = None,
    suite: list[GoldenTask] | None = None,
    audit: AuditFn | None = None,
) -> Proposal:
    """Apply, then compare behaviour before/after; revert on regression."""
    proposal = service.get_proposal(proposal_id)
    before = None
    if eval_runner is not None and eval_store is not None and suite:
        before = await eval_runner.run(
            agent_id=proposal.agent_id, suite=suite, version="before"
        )
        eval_store.save(before)

    updated = service.apply(proposal_id, force=force)
    if before is None or eval_runner is None or eval_store is None or not suite:
        _audit(audit, "evolution.proposal.applied", proposal, {"force": force})
        return updated

    after = await eval_runner.run(agent_id=proposal.agent_id, suite=suite, version="after")
    eval_store.save(after)
    regressions = compare(before, after)
    updated = service.record_eval(
        proposal_id,
        {
            "before": before.id,
            "after": after.id,
            "pass_rate": {"before": before.pass_rate, "after": after.pass_rate},
            "regressions": [item.to_dict() for item in regressions],
        },
    )
    if regressions:
        service.revert(proposal_id)
        _audit(
            audit,
            "evolution.proposal.auto_reverted",
            proposal,
            {"regressions": [item.to_dict() for item in regressions]},
        )
        raise HappyClawError(
            ErrorCode.EVOLUTION_EVAL_REGRESSED,
            "评估指标退化，已自动回滚",
        )
    _audit(audit, "evolution.proposal.applied", proposal, {"force": force, "eval": after.id})
    return updated


__all__ = ["apply_with_eval"]
