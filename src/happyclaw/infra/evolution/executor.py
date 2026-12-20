"""Self-directed execution: turn an issue into a proposal or a code job.

The runner never invents content on its own: it asks the injected generator
(the agent's own model) to rewrite the target file, then hands the result to the
deterministic gate. Without a generator it only stages work and reports why.
"""

from __future__ import annotations

import time
from collections.abc import Awaitable, Callable
from typing import Any

from happyclaw.infra.evolution.mining import Issue, IssueQueue
from happyclaw.infra.evolution.models import Proposal
from happyclaw.infra.evolution.service import EvolutionService
from happyclaw.infra.evolution.storage import JsonStore
from happyclaw.infra.evolution.targets import evolution_root
from happyclaw.infra.utils.paths import PathLayout

GenerateFn = Callable[[Issue, str], Awaitable[str]]
ApplyFn = Callable[[str], Awaitable[Proposal]]

#: Signals we mined ourselves are trustworthy evidence; anything else (imported
#: content, third-party text) may only be applied by a human.
TRUSTED_SOURCES = frozenset(
    {
        "bao_failed",
        "proposal_rejected",
        "eval_low_score",
        "hitl_denied",
        "user_correction",
    }
)
_LEVEL_RANK = {"L0": 0, "L1": 1, "L2": 2, "L3": 3, "L4": 4}


def _rank(policy: dict[str, Any]) -> int:
    """Read the *effective* level; a missing level means fully manual (L0)."""
    level = str(policy.get("effective_level") or "L0").upper()
    return _LEVEL_RANK.get(level, 0)


def _today(now: float) -> str:
    return time.strftime("%Y-%m-%d", time.gmtime(now))


class Budget:
    """Daily quotas plus a consecutive-failure circuit breaker."""

    def __init__(self, paths: PathLayout, clock: Callable[[], float] = time.time) -> None:
        self._store = JsonStore(evolution_root(paths))
        self._clock = clock

    def _load(self) -> dict[str, Any]:
        payload = self._store.read("budget.json")
        data = payload if isinstance(payload, dict) else {}
        today = _today(self._clock())
        if data.get("date") != today:
            data = {
                "date": today,
                "issues": 0,
                "applies": 0,
                "failures": 0,
                "paused_until": int(data.get("paused_until") or 0),
            }
        return data

    def _save(self, data: dict[str, Any]) -> None:
        self._store.write("budget.json", data)

    def snapshot(self) -> dict[str, Any]:
        return self._load()

    def can(self, kind: str, policy: dict[str, Any]) -> bool:
        data = self._load()
        if int(data.get("paused_until") or 0) > int(self._clock()):
            return False
        if kind == "issue":
            return int(data.get("issues") or 0) < int(policy.get("daily_issue_limit") or 0)
        if kind == "apply":
            return int(data.get("applies") or 0) < int(policy.get("daily_apply_limit") or 0)
        return True

    def spend(self, kind: str) -> None:
        data = self._load()
        key = "issues" if kind == "issue" else "applies"
        data[key] = int(data.get(key) or 0) + 1
        self._save(data)

    def record_result(self, ok: bool, policy: dict[str, Any]) -> bool:
        """Track consecutive failures; return True when the breaker tripped."""
        data = self._load()
        if ok:
            data["failures"] = 0
            self._save(data)
            return False
        failures = int(data.get("failures") or 0) + 1
        limit = max(int(policy.get("max_consecutive_failures") or 1), 1)
        if failures >= limit:
            data["failures"] = 0
            data["paused_until"] = int(self._clock()) + 86400
            self._save(data)
            return True
        data["failures"] = failures
        self._save(data)
        return False


class SelfTaskRunner:
    """Claim one issue and execute it."""

    def __init__(
        self,
        *,
        service: EvolutionService,
        queue: IssueQueue,
        budget: Budget,
        generate: GenerateFn | None = None,
        lab: Any = None,
        apply: ApplyFn | None = None,
        clock: Callable[[], float] = time.time,
    ) -> None:
        self._service = service
        self._queue = queue
        self._budget = budget
        self._generate = generate
        self._lab = lab
        self._apply = apply
        self._clock = clock

    async def run_once(self, *, agent_id: str, policy: dict[str, Any]) -> dict[str, Any]:
        if not self._budget.can("issue", policy):
            return {"skipped": "budget"}
        issues = self._queue.list(agent_id=agent_id, status="open", limit=1)
        if not issues:
            return {"skipped": "empty"}
        issue = issues[0]
        self._queue.claim(issue.id)
        try:
            if issue.kind == "code":
                result = self._run_code(issue)
            else:
                result = await self._run_content(issue, policy)
        except Exception as exc:  # noqa: BLE001 - one bad issue must not stop the loop
            self._budget.record_result(False, policy)
            self._queue.complete(issue.id)
            return {
                "issue": issue.id,
                "ok": False,
                "error": f"{type(exc).__name__}: {exc}",
            }
        skipped = bool(result.get("skipped"))
        if not skipped:
            self._budget.spend("issue")
        paused = False if skipped else self._budget.record_result(True, policy)
        self._queue.complete(issue.id)
        return {"issue": issue.id, "ok": True, "paused": paused, **result}

    def _run_code(self, issue: Issue) -> dict[str, Any]:
        if self._lab is None:
            return {"skipped": "code_lab_disabled"}
        job = self._lab.create_job(agent_id=issue.agent_id, goal=issue.title)
        job = self._lab.run_checks(job.id, ["pytest"])
        return {
            "job_id": job.id,
            "checks": [bool(item.get("ok")) for item in job.checks],
        }

    async def _run_content(
        self, issue: Issue, policy: dict[str, Any]
    ) -> dict[str, Any]:
        current = self._service.read_target(
            agent_id=issue.agent_id, kind=issue.kind, target_path=issue.target_path
        )
        if self._generate is None:
            return {"skipped": "no_generator"}
        content = (await self._generate(issue, current)).strip()
        if not content:
            return {"skipped": "empty_generation"}
        proposal = self._service.create_proposal(
            agent_id=issue.agent_id,
            kind=issue.kind,
            target_path=issue.target_path,
            title=issue.title[:80],
            rationale=f"自动发掘：{issue.evidence.get('source') or 'signal'}",
            content=content,
            evidence={"issue": issue.id, "source": issue.evidence.get("source")},
        )
        result: dict[str, Any] = {
            "proposal_id": proposal.id,
            "gate": proposal.gate.status,
        }
        source = str(issue.evidence.get("source") or "")
        if (
            self._apply is not None
            and _rank(policy) >= _LEVEL_RANK["L1"]
            and policy.get("auto_apply")
            and proposal.gate.status != "fail"
            and source in TRUSTED_SOURCES
        ):
            # ``apply`` is the evaluation-wrapped path; without it there is no
            # automated apply at all, which keeps L1 honest.
            applied = await self._apply(proposal.id)
            result["applied"] = applied.status
        elif source not in TRUSTED_SOURCES:
            result["manual_only"] = "untrusted_source"
        return result


__all__ = ["Budget", "SelfTaskRunner"]
