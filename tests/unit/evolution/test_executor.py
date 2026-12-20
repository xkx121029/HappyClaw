"""Executor: budget breaker and content/code execution."""

from __future__ import annotations

from types import SimpleNamespace
from typing import Any

from happyclaw.infra.evolution.executor import Budget, SelfTaskRunner
from happyclaw.infra.evolution.mining import IssueQueue
from happyclaw.infra.utils.paths import PathLayout

POLICY: dict[str, Any] = {
    "daily_issue_limit": 2,
    "daily_apply_limit": 1,
    "max_consecutive_failures": 2,
}


def test_budget_quotas_and_breaker(tmp_path) -> None:
    budget = Budget(PathLayout(tmp_path / "home"), clock=lambda: 1000)
    assert budget.can("issue", POLICY)
    budget.spend("issue")
    budget.spend("issue")
    assert not budget.can("issue", POLICY)

    assert budget.record_result(False, POLICY) is False
    assert budget.record_result(False, POLICY) is True
    assert not budget.can("issue", POLICY)


class FakeService:
    def __init__(self, gate: str = "pass") -> None:
        self.gate = gate
        self.created: list[dict[str, Any]] = []
        self.applied: list[tuple[str, bool]] = []

    def read_target(self, **kwargs: Any) -> str:
        return "# old\n"

    def create_proposal(self, **kwargs: Any) -> Any:
        self.created.append(kwargs)
        return SimpleNamespace(id="p1", gate=SimpleNamespace(status=self.gate))

    def apply(self, proposal_id: str, *, force: bool = False) -> Any:
        self.applied.append((proposal_id, force))
        return SimpleNamespace(status="applied")


def _queue(
    tmp_path, *, kind: str = "soul", source: str = "bao_failed"
) -> tuple[IssueQueue, Any]:
    queue = IssueQueue(PathLayout(tmp_path / "home"))
    issue = queue.add(
        agent_id="main",
        target_path="SOUL.md" if kind == "soul" else "AGENTS.md",
        kind=kind,
        title="t",
        evidence={"source": source},
        score=1.0,
        now=1,
    )
    assert issue is not None
    return queue, issue


async def test_runner_creates_proposal(tmp_path) -> None:
    service = FakeService()
    queue, issue = _queue(tmp_path)

    async def generate(item: Any, current: str) -> str:
        return "# new\n"

    runner = SelfTaskRunner(
        service=service,
        queue=queue,
        budget=Budget(PathLayout(tmp_path / "home")),
        generate=generate,
    )
    result = await runner.run_once(
        agent_id="main", policy=dict(POLICY, auto_apply=False)
    )
    assert result["proposal_id"] == "p1"
    assert "applied" not in result
    assert queue.get(issue.id).status == "done"


async def test_runner_auto_applies_through_eval_wrapper(tmp_path) -> None:
    service = FakeService()
    queue, _issue = _queue(tmp_path)
    applied: list[str] = []

    async def generate(item: Any, current: str) -> str:
        return "# new\n"

    async def apply(proposal_id: str) -> Any:
        applied.append(proposal_id)
        return SimpleNamespace(status="applied")

    runner = SelfTaskRunner(
        service=service,
        queue=queue,
        budget=Budget(PathLayout(tmp_path / "home")),
        generate=generate,
        apply=apply,
    )
    result = await runner.run_once(
        agent_id="main",
        policy=dict(POLICY, auto_apply=True, effective_level="L1"),
    )
    assert result["applied"] == "applied"
    assert applied == ["p1"]
    # The raw service apply must never be used on the automated path.
    assert service.applied == []


async def test_runner_never_auto_applies_without_eval(tmp_path) -> None:
    service = FakeService()
    queue, _issue = _queue(tmp_path)

    async def generate(item: Any, current: str) -> str:
        return "# new\n"

    runner = SelfTaskRunner(
        service=service,
        queue=queue,
        budget=Budget(PathLayout(tmp_path / "home")),
        generate=generate,
    )
    result = await runner.run_once(
        agent_id="main",
        policy=dict(POLICY, auto_apply=True, effective_level="L1"),
    )
    assert "applied" not in result
    assert service.applied == []


async def test_runner_respects_level_and_trusted_source(tmp_path) -> None:
    service = FakeService()
    queue, _issue = _queue(tmp_path)
    applied: list[str] = []

    async def generate(item: Any, current: str) -> str:
        return "# new\n"

    async def apply(proposal_id: str) -> Any:
        applied.append(proposal_id)
        return SimpleNamespace(status="applied")

    async def run(policy: dict[str, Any]) -> dict[str, Any]:
        return await SelfTaskRunner(
            service=service,
            queue=queue,
            budget=Budget(PathLayout(tmp_path / "home")),
            generate=generate,
            apply=apply,
        ).run_once(agent_id="main", policy=policy)

    # L0 keeps everything manual even when auto_apply is on.
    assert "applied" not in await run(dict(POLICY, auto_apply=True, effective_level="L0"))
    assert applied == []


async def test_runner_never_auto_applies_untrusted_evidence(tmp_path) -> None:
    queue, _issue = _queue(tmp_path, source="web_page")
    applied: list[str] = []

    async def generate(item: Any, current: str) -> str:
        return "# new\n"

    async def apply(proposal_id: str) -> Any:
        applied.append(proposal_id)
        return SimpleNamespace(status="applied")

    result = await SelfTaskRunner(
        service=FakeService(),
        queue=queue,
        budget=Budget(PathLayout(tmp_path / "home")),
        generate=generate,
        apply=apply,
    ).run_once(
        agent_id="main",
        policy=dict(POLICY, auto_apply=True, effective_level="L4"),
    )
    assert "applied" not in result
    assert result["manual_only"] == "untrusted_source"
    assert applied == []


async def test_runner_stages_code_job(tmp_path) -> None:
    class FakeLab:
        def create_job(self, *, agent_id: str, goal: str) -> Any:
            return SimpleNamespace(id="j1")

        def run_checks(self, job_id: str, checks: list[str]) -> Any:
            return SimpleNamespace(id="j1", checks=[{"ok": True}])

    queue, _issue = _queue(tmp_path, kind="code")
    runner = SelfTaskRunner(
        service=FakeService(),
        queue=queue,
        budget=Budget(PathLayout(tmp_path / "home")),
        lab=FakeLab(),
    )
    result = await runner.run_once(agent_id="main", policy=dict(POLICY))
    assert result["job_id"] == "j1"
    assert result["checks"] == [True]


async def test_runner_without_generator_skips(tmp_path) -> None:
    queue, _issue = _queue(tmp_path)
    runner = SelfTaskRunner(
        service=FakeService(),
        queue=queue,
        budget=Budget(PathLayout(tmp_path / "home")),
    )
    result = await runner.run_once(agent_id="main", policy=dict(POLICY))
    assert result["skipped"] == "no_generator"
