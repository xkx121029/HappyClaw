"""The resident self-evolution loop: mine signals, then execute one issue.

The loop is deliberately boring: a fixed delay, a policy check, one tick. All
the interesting behaviour lives in the miner and the executor, which keeps the
loop testable with a fake tick.
"""

from __future__ import annotations

import asyncio
import logging
import time
from collections.abc import Awaitable, Callable
from typing import TYPE_CHECKING, Any

from happyclaw.infra.evolution.apply_flow import apply_with_eval
from happyclaw.infra.evolution.eval.golden import GoldenTask, load_suite
from happyclaw.infra.evolution.eval.metrics import EvalStore
from happyclaw.infra.evolution.eval.runner import EvalRunner
from happyclaw.infra.evolution.executor import Budget, SelfTaskRunner
from happyclaw.infra.evolution.flags import code_lab_enabled
from happyclaw.infra.evolution.mining import IssueQueue, SignalMiner
from happyclaw.infra.evolution.policy import effective_level, paused_by_env, read_policy
from happyclaw.infra.evolution.targets import evolution_root
from happyclaw.infra.utils.paths import PathLayout

if TYPE_CHECKING:
    from happyclaw.infra.db.repos.bao_tasks import BaoTaskRepo
    from happyclaw.infra.db.repos.settings import SettingsRepo
    from happyclaw.infra.evolution.executor import ApplyFn, GenerateFn
    from happyclaw.infra.evolution.models import Proposal
    from happyclaw.infra.evolution.service import EvolutionService

logger = logging.getLogger(__name__)

TickFn = Callable[[], Awaitable[dict[str, Any]]]


class EvolutionLoop:
    """Run ``tick`` every ``mine_interval_s`` seconds, honouring the pause switch."""

    def __init__(
        self,
        *,
        tick: TickFn,
        settings_repo: SettingsRepo | None = None,
        first_delay_s: int = 60,
        interval_s: int = 21600,
        clock: Callable[[], float] = time.time,
    ) -> None:
        self._tick = tick
        self._settings = settings_repo
        self._first_delay_s = max(int(first_delay_s), 0)
        self._default_interval_s = max(int(interval_s), 60)
        self._clock = clock

    async def run(self) -> None:
        await asyncio.sleep(self._first_delay_s)
        while True:
            try:
                await self.tick_once()
            except asyncio.CancelledError:
                raise
            except Exception:  # pragma: no cover - the loop must survive a bad tick
                logger.exception("evolution tick failed")
            await asyncio.sleep(self._interval())

    async def tick_once(self) -> dict[str, Any]:
        policy = read_policy(self._settings)
        if policy.get("paused") or paused_by_env():
            return {"skipped": "paused"}
        return await self._tick()

    def _interval(self) -> int:
        policy = read_policy(self._settings)
        try:
            value = int(policy.get("mine_interval_s") or self._default_interval_s)
        except (TypeError, ValueError):
            value = self._default_interval_s
        return max(value, 60)


class EvolutionRuntime:
    """Wire mining + execution into one tick for the server boot hook."""

    def __init__(
        self,
        *,
        paths: PathLayout,
        settings_repo: SettingsRepo | None,
        bao_repo: BaoTaskRepo | None,
        service_factory: Callable[[], EvolutionService],
        lab_factory: Callable[[], Any],
        generate: GenerateFn | None,
        apply: ApplyFn | None = None,
        eval_runner_factory: Callable[[], EvalRunner | None] | None = None,
        suite: list[GoldenTask] | None = None,
        audit: Callable[..., None] | None = None,
        audit_repo: Any | None = None,
        trust_ok: bool = True,
        agent_id: str = "main",
        user_id: int | None = None,
        clock: Callable[[], float] = time.time,
    ) -> None:
        self._paths = paths
        self._settings = settings_repo
        self._bao_repo = bao_repo
        self._service_factory = service_factory
        self._lab_factory = lab_factory
        self._generate = generate
        self._apply = apply
        self._eval_runner_factory = eval_runner_factory
        self._suite = list(suite or [])
        self._audit = audit
        self._audit_repo = audit_repo
        self._trust_ok = trust_ok
        self._agent_id = agent_id
        self._user_id = user_id
        self._clock = clock

    async def tick(self) -> dict[str, Any]:
        policy = read_policy(self._settings)
        if policy.get("paused") or paused_by_env():
            return {"skipped": "paused"}
        service = self._service_factory()
        lab = self._lab_factory()
        level, reason = effective_level(
            policy,
            code_lab=code_lab_enabled() and lab is not None,
            build=bool(policy.get("build_enabled")),
            canary=True,
            trust_ok=self._trust_ok,
        )
        policy = {**policy, "effective_level": level}
        queue = IssueQueue(self._paths)
        snapshots = EvalStore(self._paths).list(agent_id=self._agent_id, limit=20)
        miner = SignalMiner(
            bao_repo=self._bao_repo,
            proposals=service.list_proposals(agent_id=self._agent_id, limit=200),
            eval_snapshots=snapshots,
            audit_repo=self._audit_repo,
            clock=self._clock,
        )
        added = 0
        for candidate in miner.mine(agent_id=self._agent_id, user_id=self._user_id):
            if queue.add(**candidate) is not None:
                added += 1
        runner = SelfTaskRunner(
            service=service,
            queue=queue,
            budget=Budget(self._paths, clock=self._clock),
            generate=self._generate,
            lab=lab,
            apply=self._apply_for(service),
            clock=self._clock,
        )
        result = await runner.run_once(agent_id=self._agent_id, policy=policy)
        return {"mined": added, "level": level, "downgrade_reason": reason, **result}

    def _apply_for(self, service: EvolutionService) -> ApplyFn | None:
        """Auto-apply is only legal through the evaluation wrapper (L1+)."""
        if self._apply is not None:
            return self._apply
        if self._eval_runner_factory is None or not self._suite:
            return None
        runner = self._eval_runner_factory()
        if runner is None:
            return None

        async def apply(proposal_id: str) -> Proposal:
            return await apply_with_eval(
                service=service,
                proposal_id=proposal_id,
                eval_runner=runner,
                eval_store=EvalStore(self._paths),
                suite=self._suite,
                audit=self._audit,
            )

        return apply


def _strip_fences(text: str) -> str:
    body = text.strip()
    if body.startswith("```"):
        lines = body.splitlines()
        if lines:
            lines = lines[1:]
        if lines and lines[-1].strip().startswith("```"):
            lines = lines[:-1]
        body = "\n".join(lines).strip()
    return body


def build_runtime(server: Any, *, agent_id: str = "main") -> EvolutionRuntime:
    """Wire the runtime from a live server object (duck-typed on purpose)."""
    from happyclaw.infra.evolution import audit as evolution_audit
    from happyclaw.infra.evolution.code_lab import CodeLab
    from happyclaw.infra.evolution.flags import code_lab_enabled
    from happyclaw.infra.evolution.policy import read_policy
    from happyclaw.infra.evolution.service import EvolutionService

    services = getattr(server, "services", None)
    settings = getattr(services, "settings_repo", None) if services is not None else None
    bao_repo = getattr(services, "bao_task_repo", None) if services is not None else None
    owner = getattr(services, "owner", None) if services is not None else None
    user_id: int | None = None
    if owner is not None:
        try:
            user_id = owner.owner_id()
        except Exception:  # noqa: BLE001 - owner id is best effort
            user_id = None

    def service_factory() -> EvolutionService:
        return EvolutionService(
            paths=server.paths, settings_repo=settings, bao_repo=bao_repo
        )

    def lab_factory() -> Any:
        return CodeLab(paths=server.paths) if code_lab_enabled() else None

    registry = getattr(getattr(server, "app_runtime", None), "agent_registry", None)
    if registry is not None:
        try:
            registry.get_agent(agent_id)
        except Exception:  # noqa: BLE001 - no live agent, no generation
            registry = None

    generate = None
    if registry is not None:

        async def generate(issue: Any, current: str) -> str:
            prompt = (
                "你是自我改进器。请根据问题证据改写目标文件，只输出完整的新文件内容，"
                "不要解释，不要代码围栏。\n\n"
                f"目标文件：{issue.target_path}\n"
                f"问题证据：{issue.evidence}\n\n"
                f"当前内容：\n{current}\n"
            )
            parts: list[str] = []
            request = {
                "messages": [{"role": "user", "content": prompt}],
                "thread_id": f"evolve-{issue.id}",
            }
            async for chunk in registry.stream(agent_id, request):
                if (
                    isinstance(chunk, dict)
                    and chunk.get("type") == "token"
                    and isinstance(chunk.get("content"), str)
                ):
                    parts.append(chunk["content"])
            return _strip_fences("".join(parts))

    def eval_runner_factory() -> EvalRunner | None:
        """Evaluation needs a live agent and the switch; otherwise stay manual."""
        if registry is None:
            return None
        if not read_policy(settings).get("eval_on_apply"):
            return None
        try:
            registry.get_agent(agent_id)
        except Exception:  # noqa: BLE001 - no live agent means "cannot evaluate"
            return None
        policy = read_policy(settings)
        return EvalRunner(
            stream=registry.stream,
            timeout_s=int(policy.get("task_timeout_s") or 120),
        )

    def audit(**kwargs: Any) -> None:
        evolution_audit.record(server, **kwargs)

    suite = load_suite(evolution_root(server.paths) / "golden" / "tasks.json")

    return EvolutionRuntime(
        paths=server.paths,
        settings_repo=settings,
        bao_repo=bao_repo,
        service_factory=service_factory,
        lab_factory=lab_factory,
        generate=generate,
        apply=None,
        eval_runner_factory=eval_runner_factory,
        suite=suite,
        audit=audit,
        audit_repo=getattr(services, "audit_repo", None),
        trust_ok=bool(getattr(server, "evolution_trust_ok", True)),
        agent_id=agent_id,
        user_id=user_id,
    )


__all__ = ["EvolutionLoop", "EvolutionRuntime", "build_runtime"]
