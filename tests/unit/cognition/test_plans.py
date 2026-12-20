"""Durable plans: a plan outlives the turn that built it."""

from __future__ import annotations

from happyclaw.infra.cognition.planner import (
    DecisionPlan,
    DecisionPlanner,
    DecisionStep,
    PlanProgress,
    StepOutcome,
)
from happyclaw.infra.cognition.plans import PlanStore, StoredPlan, continuation
from happyclaw.infra.cognition.service import CognitionService
from happyclaw.infra.utils.paths import PathLayout


def _plan(task: str = "部署 服务") -> DecisionPlan:
    return DecisionPlanner().plan(task)


def _store(tmp_path) -> PlanStore:
    return PlanStore(PathLayout(tmp_path / "home"), clock=lambda: 1000)


def test_open_for_finds_unfinished_plans_only(tmp_path) -> None:
    store = _store(tmp_path)
    steps = (
        DecisionStep(id="ground", action="核对输入", rationale=""),
        DecisionStep(id="execute", action="执行任务", rationale=""),
    )
    open_plan = store.save(DecisionPlan(task="部署 服务 失败 排查", steps=steps))
    store.record(
        open_plan.id,
        PlanProgress(task="部署 服务 失败 排查", done=("ground",), remaining=("execute",)),
    )
    finished = store.save(DecisionPlan(task="整理 文档 结构", steps=steps))
    store.record(finished.id, PlanProgress(task="整理 文档 结构", done=("ground", "execute")))

    matches = store.open_for("部署 新服务 失败")
    assert [item.id for item, _ in matches] == [open_plan.id]
    # A finished plan is a procedure, not work to continue.
    assert store.open_for("整理 项目 文档") == []


def test_open_for_skips_a_plan_with_failed_steps(tmp_path) -> None:
    store = _store(tmp_path)
    steps = (DecisionStep(id="ground", action="核对输入", rationale=""),)
    stored = store.save(DecisionPlan(task="部署 服务 失败 排查", steps=steps))
    store.record(
        stored.id,
        PlanProgress(
            task="部署 服务 失败 排查", failed=("ground",), remaining=("ground",)
        ),
    )
    # A broken plan needs repair, not blind continuation.
    assert store.open_for("部署 新服务 失败") == []


def test_continuation_keeps_only_the_remaining_steps(tmp_path) -> None:
    store = _store(tmp_path)
    steps = (
        DecisionStep(id="ground", action="核对输入", rationale=""),
        DecisionStep(id="recall", action="复用经验", rationale="", depends_on=("ground",)),
        DecisionStep(id="execute", action="执行任务", rationale="", depends_on=("recall",)),
    )
    stored = store.save(DecisionPlan(task="部署 服务 失败 排查", steps=steps))
    store.record(
        stored.id,
        PlanProgress(
            task="部署 服务 失败 排查", done=("ground", "recall"), remaining=("execute",)
        ),
    )
    matches = store.open_for("部署 新服务 失败")
    assert matches
    plan = continuation(matches[0][0], matches[0][1])
    assert [step.id for step in plan.steps] == ["execute"]
    # The dependency on a finished step is satisfied, so it is dropped.
    assert plan.steps[0].depends_on == ()
    assert plan.resumed_from == stored.id
    assert plan.done == ("ground", "recall")
    assert "续接未完成计划" in plan.warnings[-1]


def test_save_and_load_roundtrip(tmp_path) -> None:
    store = _store(tmp_path)
    stored = store.save(_plan())
    assert stored.id
    assert stored.progress is None
    assert stored.complete is False

    restored = store.load(stored.id)
    assert restored is not None
    assert restored.id == stored.id
    assert [step.id for step in restored.plan.steps] == [
        step.id for step in stored.plan.steps
    ]
    assert restored.plan.memory == stored.plan.memory


def test_load_unknown_plan_returns_none(tmp_path) -> None:
    store = _store(tmp_path)
    assert store.load("missing") is None
    assert store.load("") is None


def test_record_attaches_progress(tmp_path) -> None:
    store = _store(tmp_path)
    stored = store.save(_plan())
    progress = DecisionPlanner().track(
        stored.plan, [StepOutcome(step.id) for step in stored.plan.steps]
    )

    updated = store.record(stored.id, progress)
    assert updated is not None
    assert updated.complete is True
    assert updated.progress is not None
    assert updated.progress.done == progress.done

    # Progress survives a reload, so the next turn resumes instead of restarting.
    reloaded = store.load(stored.id)
    assert reloaded is not None
    assert reloaded.progress is not None
    assert reloaded.progress.done == progress.done


def test_record_unknown_plan_returns_none(tmp_path) -> None:
    store = _store(tmp_path)
    progress = PlanProgress(task="t")
    assert store.record("missing", progress) is None


def test_saving_under_the_same_id_keeps_identity_and_progress(tmp_path) -> None:
    store = _store(tmp_path)
    stored = store.save(_plan())
    progress = DecisionPlanner().track(stored.plan, [StepOutcome("execute")])
    store.record(stored.id, progress)

    repaired = DecisionPlan(
        task=stored.plan.task,
        steps=(DecisionStep(id="execute", action="重试", rationale="修复"),),
    )
    again = store.save(repaired, plan_id=stored.id)
    assert again.id == stored.id
    assert again.created_at == stored.created_at
    assert again.progress is not None
    assert [step.id for step in again.plan.steps] == ["execute"]


def test_list_returns_newest_first(tmp_path) -> None:
    now = {"value": 1000.0}
    store = PlanStore(PathLayout(tmp_path / "home"), clock=lambda: now["value"])
    first = store.save(_plan("部署 服务"))
    now["value"] += 10
    second = store.save(_plan("整理 文档"))

    listed = store.recent()
    assert [item.id for item in listed] == [second.id, first.id]
    assert store.recent(limit=1)[0].id == second.id


def test_stored_plan_rejects_bad_payloads() -> None:
    assert StoredPlan.from_dict(None) is None
    assert StoredPlan.from_dict({"plan": {}}) is None
    assert StoredPlan.from_dict({"id": "p1"}) is None


def test_service_tracks_a_stored_plan(tmp_path) -> None:
    service = CognitionService(PathLayout(tmp_path / "home"), clock=lambda: 1000)
    stored = service.save_plan(service.plan("部署 服务"))
    assert service.load_plan(stored.id) is not None

    tracked = service.track_stored(stored.id, [StepOutcome("execute")])
    assert tracked is not None
    updated, progress = tracked
    assert "execute" in progress.done
    assert updated.progress is not None
    assert updated.progress.done == progress.done

    assert service.track_stored("missing", []) is None
    assert [item.id for item in service.list_plans()] == [stored.id]


def test_finishing_a_plan_writes_an_episode(tmp_path) -> None:
    service = CognitionService(PathLayout(tmp_path / "home"), clock=lambda: 1000)
    service.remember(
        task="部署 服务 失败 排查",
        outcome="端口被占用",
        lessons=("先检查端口占用",),
    )
    stored = service.save_plan(service.plan("部署 服务 失败 排查"))
    service.track_stored(
        stored.id, [StepOutcome(step.id) for step in stored.plan.steps]
    )

    plan_episodes = [
        item for item in service.memory.list_episodes() if "plan" in item.tags
    ]
    assert len(plan_episodes) == 1
    assert plan_episodes[0].task == "部署 服务 失败 排查"
    assert plan_episodes[0].success is True
    # The evidence steps become the lessons the next similar task can reuse.
    assert "复用历史经验" in plan_episodes[0].lessons

    # Tracking the same finished plan again must not duplicate the episode.
    service.track_stored(
        stored.id, [StepOutcome(step.id) for step in stored.plan.steps]
    )
    assert (
        len([item for item in service.memory.list_episodes() if "plan" in item.tags])
        == 1
    )


def test_unfinished_plan_writes_no_episode(tmp_path) -> None:
    service = CognitionService(PathLayout(tmp_path / "home"), clock=lambda: 1000)
    stored = service.save_plan(service.plan("部署 服务"))
    service.track_stored(stored.id, [StepOutcome("execute")])

    assert [item for item in service.memory.list_episodes() if "plan" in item.tags] == []


def test_open_plans_excludes_finished_ones(tmp_path) -> None:
    service = CognitionService(PathLayout(tmp_path / "home"), clock=lambda: 1000)
    open_plan = service.save_plan(service.plan("部署 服务"))
    done_plan = service.save_plan(service.plan("整理 文档"))
    service.track_stored(
        done_plan.id, [StepOutcome(step.id) for step in done_plan.plan.steps]
    )

    assert [item.id for item in service.open_plans()] == [open_plan.id]


def _finish(service: CognitionService, task: str):
    stored = service.save_plan(service.plan(task))
    service.track_stored(
        stored.id, [StepOutcome(step.id) for step in stored.plan.steps]
    )
    return stored


def test_failed_plan_steps_feed_the_causal_journal(tmp_path) -> None:
    service = CognitionService(PathLayout(tmp_path / "home"), clock=lambda: 1000)
    service.remember(
        task="部署 服务 失败 排查",
        outcome="端口被占用",
        lessons=("先检查端口占用",),
    )
    stored = service.save_plan(service.plan("部署 服务 失败 排查"))
    service.track_stored(stored.id, [StepOutcome("recall", status="failed")])

    observations = service.causal_journal.observations()
    assert any(
        item.cause == "复用历史经验" and item.effect == "任务失败"
        for item in observations
    )

    # Tracking the same failure again must not duplicate the observation.
    service.track_stored(stored.id, [StepOutcome("recall", status="failed")])
    assert len(service.causal_journal.observations()) == 1


def test_repeated_failed_steps_become_a_risk(tmp_path) -> None:
    service = CognitionService(PathLayout(tmp_path / "home"), clock=lambda: 1000)
    service.remember(
        task="部署 服务 失败 排查",
        outcome="端口被占用",
        lessons=("先检查端口占用",),
    )
    for _ in range(2):
        stored = service.save_plan(service.plan("部署 服务 失败 排查"))
        service.track_stored(stored.id, [StepOutcome("recall", status="failed")])

    risks = service.causal_journal.risks()
    assert any(edge.cause == "复用历史经验" for edge in risks)

    # The learned pattern now shows up as a risk step in the next plan.
    plan = service.plan("部署 新服务 失败", use_causal=True)
    risk = next(step for step in plan.steps if step.id == "risk")
    assert "复用历史经验" in risk.rationale


def test_finished_plan_records_success_observations(tmp_path) -> None:
    service = CognitionService(PathLayout(tmp_path / "home"), clock=lambda: 1000)
    service.remember(
        task="部署 服务 失败 排查",
        outcome="端口被占用",
        lessons=("先检查端口占用",),
    )
    stored = service.save_plan(service.plan("部署 服务 失败 排查"))
    service.track_stored(
        stored.id, [StepOutcome(step.id) for step in stored.plan.steps]
    )

    observations = service.causal_journal.observations()
    assert any(
        item.cause == "复用历史经验" and item.effect == "任务成功"
        for item in observations
    )


def test_composed_task_chains_two_finished_procedures(tmp_path) -> None:
    service = CognitionService(PathLayout(tmp_path / "home"), clock=lambda: 1000)
    service.remember(
        task="部署 服务 失败 排查",
        outcome="端口被占用",
        lessons=("先检查端口占用",),
    )
    service.remember(task="整理 文档 结构", outcome="先列大纲", lessons=("先列大纲",))
    deploy = _finish(service, "部署 服务 失败 排查")
    docs = _finish(service, "整理 文档 结构")

    plan = service.plan("部署 服务 失败 排查 并 整理 文档")
    reuse = [step for step in plan.steps if step.id.startswith("reuse")]
    # Each part of the composed task retrieves its own procedure.
    assert [step.evidence for step in reuse] == [(deploy.id,), (docs.id,)]


def test_similar_returns_finished_plans_only(tmp_path) -> None:
    service = CognitionService(PathLayout(tmp_path / "home"), clock=lambda: 1000)
    done = _finish(service, "部署 服务 失败 排查")
    service.save_plan(service.plan("部署 服务 失败 排查"))  # never tracked

    matches = service.plans.similar("部署 新服务 失败")
    assert [item.id for item, _ in matches] == [done.id]
    assert matches[0][1] > 0.6


def test_similar_ignores_unrelated_tasks(tmp_path) -> None:
    service = CognitionService(PathLayout(tmp_path / "home"), clock=lambda: 1000)
    _finish(service, "部署 服务 失败 排查")

    # Reusing the wrong procedure is worse than planning from scratch.
    assert service.plans.similar("安排 本周 日程") == []


def test_similar_orders_by_score(tmp_path) -> None:
    service = CognitionService(PathLayout(tmp_path / "home"), clock=lambda: 1000)
    exact = _finish(service, "部署 服务 失败 排查")
    _finish(service, "部署 服务 失败 排查 日志 回滚")

    matches = service.plans.similar("部署 服务 失败 排查", limit=2)
    assert matches[0][0].id == exact.id
    assert matches[0][1] >= matches[1][1]
