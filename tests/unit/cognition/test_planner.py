"""Planner: ordered, evidence-backed multi-step decisions."""

from __future__ import annotations

from happyclaw.infra.cognition.fusion import MultimodalFuser
from happyclaw.infra.cognition.knowledge import KnowledgeAtom
from happyclaw.infra.cognition.memory import TransferPlan
from happyclaw.infra.cognition.planner import (
    DecisionPlan,
    DecisionPlanner,
    PlanTemplate,
    StepOutcome,
    split_task,
)
from happyclaw.infra.cognition.reasoning import CausalEdge, Fact, ReasoningEngine, Rule
from happyclaw.infra.cognition.schema import Modality, Percept


def test_plan_warns_about_contradictory_conclusions() -> None:
    engine = ReasoningEngine(
        [Fact.of("服务器 内存 高")],
        [
            Rule.of("r1", ("服务器 内存 高",), "需要 扩容"),
            Rule.of("r2", ("服务器 内存 高",), "不需要 扩容"),
        ],
    )
    plan = DecisionPlanner().plan("扩容 判断", chain=engine.query("需要 扩容"))
    assert any("自相矛盾" in warning for warning in plan.warnings)


def test_plan_cites_the_transfer_success_rate() -> None:
    transfer = TransferPlan(
        task="扩容",
        lessons=("先看监控",),
        sources=("e1",),
        confidence=0.8,
        success_rate=0.25,
        samples=4,
    )
    plan = DecisionPlanner().plan("扩容", transfer=transfer)
    recall = next(step for step in plan.steps if step.id == "recall")
    assert "成功率 25%" in recall.rationale
    assert any("成功率仅 25%" in warning for warning in plan.warnings)
    # The same numbers are exposed structurally, so a caller can audit the
    # confidence instead of parsing the rationale text.
    assert plan.to_dict()["memory"]["samples"] == 4
    assert plan.to_dict()["memory"]["success_rate"] == 0.25


def test_plan_confidence_follows_the_success_rate() -> None:
    def _plan(success_rate: float):
        transfer = TransferPlan(
            task="扩容",
            lessons=("先看监控",),
            sources=("e1",),
            confidence=0.8,
            success_rate=success_rate,
            samples=2,
        )
        return DecisionPlanner().plan("扩容", transfer=transfer)

    assert _plan(1.0).confidence > _plan(0.0).confidence


def test_plan_reuses_a_finished_procedure() -> None:
    template = PlanTemplate(
        id="p1",
        task="部署 服务 失败 排查",
        steps=("核对多模态输入", "复用历史经验"),
        confidence=0.8,
    )
    plan = DecisionPlanner().plan("部署 新服务 失败", templates=(template,))
    reuse = next(step for step in plan.steps if step.id == "reuse")
    assert "部署 服务 失败 排查" in reuse.action
    # The rationale names the order of work, not just the source plan.
    assert "核对多模态输入 → 复用历史经验" in reuse.rationale
    assert reuse.evidence == ("p1",)
    execute = next(step for step in plan.steps if step.id == "execute")
    assert "reuse" in execute.depends_on

    # A template is evidence, so it raises confidence over planning from scratch.
    assert plan.confidence > DecisionPlanner().plan("部署 新服务 失败").confidence


def test_plan_ignores_an_empty_template() -> None:
    plan = DecisionPlanner().plan(
        "部署 新服务 失败", templates=(PlanTemplate(id="p1", task="t"),)
    )
    assert all(step.id != "reuse" for step in plan.steps)


def test_plan_chains_two_learned_procedures() -> None:
    deploy = PlanTemplate(
        id="p1", task="部署 服务 失败 排查", steps=("核对多模态输入",), confidence=0.8
    )
    docs = PlanTemplate(
        id="p2", task="整理 文档 结构", steps=("复用历史经验",), confidence=0.7
    )
    plan = DecisionPlanner().plan("部署 服务 并 整理 文档", templates=(deploy, docs))
    reuse = [step for step in plan.steps if step.id.startswith("reuse")]
    assert [step.id for step in reuse] == ["reuse", "reuse-2"]
    assert [step.evidence for step in reuse] == [("p1",), ("p2",)]
    execute = next(step for step in plan.steps if step.id == "execute")
    assert {"reuse", "reuse-2"} <= set(execute.depends_on)


def test_split_task_keeps_single_tasks_whole() -> None:
    assert split_task("部署 服务 失败 排查") == ("部署 服务 失败 排查",)
    assert split_task("部署 服务 并 整理 文档") == ("部署 服务", "整理 文档")
    assert split_task("部署 服务，整理 文档") == ("部署 服务", "整理 文档")
    assert split_task("deploy service and tidy docs") == ("deploy service", "tidy docs")
    # 「合并」 must not be split: the separator needs surrounding spaces.
    assert split_task("合并 文档") == ("合并 文档",)


def test_plan_cites_a_stale_cross_modal_conflict() -> None:
    context = MultimodalFuser().fuse(
        [
            Percept(
                id="p1",
                modality=Modality.TEXT,
                content="服务器 内存 使用率 98%",
                created_at=1_700_000_000,
            ),
            Percept(
                id="p2",
                modality=Modality.IMAGE,
                content="监控截图：服务器 内存 使用率 62%",
                created_at=1_699_990_000,
            ),
        ]
    )
    plan = DecisionPlanner().plan("判断监控是否一致", context=context)
    perceive = next(step for step in plan.steps if step.id == "perceive")
    # The operator must see that the disagreement may be staleness, not a fault.
    assert "可能已过期" in perceive.rationale
    # And that the value moved, which is the actionable part.
    assert "跨模态趋势" in perceive.rationale
    assert "从 62 变为 98" in perceive.rationale


def test_plan_cites_known_failure_patterns() -> None:
    risks = (
        CausalEdge(cause="工具 shell", effect="任务失败", strength=0.8, observations=3),
        CausalEdge(cause="跳过 校验", effect="任务失败", strength=0.7, observations=2),
    )
    plan = DecisionPlanner().plan("部署 新服务", risks=risks)
    risk = next(step for step in plan.steps if step.id == "risk")
    assert "工具 shell" in risk.rationale
    assert "强度 0.80" in risk.rationale
    assert risk.evidence == ("工具 shell→任务失败", "跳过 校验→任务失败")
    execute = next(step for step in plan.steps if step.id == "execute")
    assert "risk" in execute.depends_on
    # Known risks are evidence, so they raise confidence over a blind plan.
    assert plan.confidence > DecisionPlanner().plan("部署 新服务").confidence


def test_plan_orders_steps_and_dependencies() -> None:
    context = MultimodalFuser().fuse(
        [Percept(id="p1", modality=Modality.TEXT, content="服务器 内存 告警")]
    )
    transfer = TransferPlan(
        task="扩容",
        lessons=("先看监控",),
        sources=("e1",),
        confidence=0.8,
    )
    knowledge = (
        KnowledgeAtom(
            id="k1",
            statement="「内存 告警」反复出现",
            kind="cooccurrence",
            support=2,
            confidence=0.7,
        ),
    )
    chain = ReasoningEngine(
        [Fact.of("内存 高")],
        [Rule.of("r1", ("内存 高",), "需要 扩容")],
    ).query("需要 扩容")

    plan = DecisionPlanner().plan(
        "扩容",
        context=context,
        transfer=transfer,
        knowledge=knowledge,
        chain=chain,
    )
    assert [step.id for step in plan.steps] == [
        "perceive",
        "recall",
        "ground",
        "verify",
        "execute",
        "record",
    ]
    assert plan.steps[-2].depends_on == ("perceive", "recall", "ground", "verify")
    assert plan.steps[-1].depends_on == ("execute",)
    assert plan.confidence > 0.5
    assert plan.warnings == ()
    assert "r1" in plan.steps[3].evidence


def test_plan_without_evidence_still_executes_and_records() -> None:
    plan = DecisionPlanner().plan("一个普通任务")
    assert [step.id for step in plan.steps] == ["execute", "record"]
    assert plan.steps[0].depends_on == ()
    assert plan.confidence == 0.5


def test_perceive_step_cites_cross_modal_associations() -> None:
    context = MultimodalFuser().fuse(
        [
            Percept(id="p1", modality=Modality.TEXT, content="服务器 内存 告警"),
            Percept(id="p2", modality=Modality.IMAGE, content="监控截图：服务器 内存 98%"),
        ]
    )
    plan = DecisionPlanner().plan("判断监控是否一致", context=context)
    perceive = next(step for step in plan.steps if step.id == "perceive")
    assert "跨模态关联" in perceive.rationale
    assert "「内存」同时出现在 text 与 image" in perceive.rationale


def test_perceive_step_cites_cross_modal_conflicts() -> None:
    context = MultimodalFuser().fuse(
        [
            Percept(id="p1", modality=Modality.TEXT, content="服务器 内存 使用率 98%"),
            Percept(id="p2", modality=Modality.IMAGE, content="监控截图：服务器 内存 使用率 62%"),
        ]
    )
    plan = DecisionPlanner().plan("核对这条监控", context=context)
    perceive = next(step for step in plan.steps if step.id == "perceive")
    assert "跨模态冲突" in perceive.rationale
    assert "98" in perceive.rationale
    assert "62" in perceive.rationale


def _full_plan():
    context = MultimodalFuser().fuse(
        [Percept(id="p1", modality=Modality.TEXT, content="服务器 内存 告警")]
    )
    transfer = TransferPlan(task="扩容", lessons=("先看监控",), sources=("e1",), confidence=0.8)
    knowledge = (
        KnowledgeAtom(
            id="k1",
            statement="「内存 告警」反复出现",
            kind="cooccurrence",
            support=2,
            confidence=0.7,
        ),
    )
    chain = ReasoningEngine(
        [Fact.of("内存 高")],
        [Rule.of("r1", ("内存 高",), "需要 扩容")],
    ).query("需要 扩容")
    return DecisionPlanner().plan(
        "扩容", context=context, transfer=transfer, knowledge=knowledge, chain=chain
    )


def test_track_without_outcomes_reports_the_first_step() -> None:
    plan = _full_plan()
    progress = DecisionPlanner().track(plan, [])
    assert progress.done == ()
    assert progress.next_step == "perceive"
    assert progress.confidence == 0.0
    assert progress.complete is False
    # ``execute`` waits on every evidence step, so it starts blocked.
    assert "execute" in progress.blocked
    assert any("execute" in note for note in progress.notes)


def test_track_advances_and_unblocks_dependants() -> None:
    plan = _full_plan()
    progress = DecisionPlanner().track(plan, [StepOutcome("perceive")])
    assert progress.done == ("perceive",)
    assert progress.next_step == "recall"
    assert "execute" in progress.blocked

    all_evidence = [
        StepOutcome("perceive"),
        StepOutcome("recall"),
        StepOutcome("ground"),
        StepOutcome("verify"),
    ]
    progress = DecisionPlanner().track(plan, all_evidence)
    assert progress.next_step == "execute"
    assert progress.blocked == ("record",)
    assert progress.confidence > 0


def test_track_blocks_dependants_of_a_failed_step() -> None:
    plan = _full_plan()
    progress = DecisionPlanner().track(plan, [StepOutcome("perceive", status="failed")])
    assert progress.failed == ("perceive",)
    assert "execute" in progress.blocked
    assert progress.complete is False


def test_track_reports_completion() -> None:
    plan = _full_plan()
    outcomes = [StepOutcome(step.id) for step in plan.steps]
    progress = DecisionPlanner().track(plan, outcomes)
    assert progress.complete is True
    assert progress.next_step is None
    assert progress.remaining == ()
    assert progress.confidence > 0.5


def test_plan_roundtrips_through_dict() -> None:
    plan = _full_plan()
    restored = DecisionPlan.from_dict(plan.to_dict())
    assert [step.id for step in restored.steps] == [step.id for step in plan.steps]
    assert restored.steps[0].depends_on == plan.steps[0].depends_on
    assert DecisionPlan.from_dict({"steps": [{"no_id": True}]}).steps == ()


def test_plan_warns_when_chain_is_incomplete() -> None:
    chain = ReasoningEngine([], []).query("无法证明的结论")
    plan = DecisionPlanner().plan("任务", chain=chain)
    assert plan.warnings
    assert "无法证明的结论" in plan.warnings[0]
    assert [step.id for step in plan.steps] == ["execute", "record"]
    assert plan.gaps == ()


def test_plan_turns_missing_premises_into_a_verify_step() -> None:
    engine = ReasoningEngine(
        [Fact.of("服务器 内存 高")],
        [Rule.of("r1", ("服务器 内存 高", "阈值 已超"), "需要 扩容", 0.9)],
    )
    chain = engine.query("需要 扩容")
    gaps = engine.gaps("需要 扩容")
    plan = DecisionPlanner().plan("扩容", chain=chain, gaps=gaps)
    assert [step.id for step in plan.steps] == ["verify", "execute", "record"]
    verify = plan.steps[0]
    assert "补齐推理前提" in verify.action
    assert "阈值 已超" in verify.rationale
    assert verify.evidence == ("r1",)
    assert plan.gaps == gaps
    assert plan.steps[1].depends_on == ("verify",)


def test_plan_roundtrips_gaps() -> None:
    engine = ReasoningEngine(
        [Fact.of("服务器 内存 高")],
        [Rule.of("r1", ("服务器 内存 高", "阈值 已超"), "需要 扩容", 0.9)],
    )
    plan = DecisionPlanner().plan(
        "扩容", chain=engine.query("需要 扩容"), gaps=engine.gaps("需要 扩容")
    )
    restored = DecisionPlan.from_dict(plan.to_dict())
    assert restored.gaps[0].missing == ("阈值 已超",)
    assert restored.gaps[0].rule_id == "r1"


def test_replan_without_failures_keeps_the_plan() -> None:
    plan = _full_plan()
    result = DecisionPlanner().replan(plan, [StepOutcome("perceive")])
    assert result.plan is plan
    assert result.added == ()
    assert result.dropped == ()
    assert "没有失败步骤" in result.reason
    assert "perceive" not in result.kept
    assert "execute" in result.kept


def test_replan_replaces_failed_step_and_relinks_dependants() -> None:
    plan = _full_plan()
    result = DecisionPlanner().replan(
        plan, [StepOutcome("perceive", status="failed", note="截图无法读取")]
    )
    assert result.added == ("recover-perceive",)
    assert result.dropped == ()
    assert [step.id for step in result.plan.steps] == [
        "recover-perceive",
        "recall",
        "ground",
        "verify",
        "execute",
        "record",
    ]
    repair = result.plan.steps[0]
    assert "截图无法读取" in repair.rationale
    assert repair.confidence == 0.5
    execute = next(step for step in result.plan.steps if step.id == "execute")
    assert "recover-perceive" in execute.depends_on
    assert "perceive" not in execute.depends_on
    assert result.plan.warnings[-1].startswith("已重规划")


def test_replan_drops_completed_steps() -> None:
    plan = _full_plan()
    result = DecisionPlanner().replan(
        plan,
        [
            StepOutcome("perceive"),
            StepOutcome("recall"),
            StepOutcome("ground", status="failed"),
        ],
    )
    assert result.dropped == ("perceive", "recall")
    assert result.added == ("recover-ground",)
    assert [step.id for step in result.plan.steps] == [
        "recover-ground",
        "verify",
        "execute",
        "record",
    ]
    execute = next(step for step in result.plan.steps if step.id == "execute")
    assert execute.depends_on == ("recover-ground", "verify")


def test_replan_cites_transferable_lessons() -> None:
    plan = _full_plan()
    result = DecisionPlanner().replan(
        plan, [StepOutcome("execute", status="failed")], lessons=("先看监控", "再回滚")
    )
    repair = next(step for step in result.plan.steps if step.id == "recover-execute")
    assert "参考经验：先看监控；再回滚" in repair.rationale
    # ``record`` depended on ``execute``, so it now waits on the repair.
    record = next(step for step in result.plan.steps if step.id == "record")
    assert record.depends_on == ("recover-execute",)


def test_replan_treats_skipped_dependency_as_satisfied() -> None:
    plan = _full_plan()
    result = DecisionPlanner().replan(
        plan,
        [StepOutcome("perceive", status="skipped"), StepOutcome("recall", status="failed")],
    )
    assert result.dropped == ("perceive",)
    execute = next(step for step in result.plan.steps if step.id == "execute")
    assert execute.depends_on == ("recover-recall", "ground", "verify")


def test_replan_of_empty_plan_is_a_noop() -> None:
    plan = DecisionPlan(task="空计划")
    result = DecisionPlanner().replan(plan, [])
    assert result.plan is plan
    assert "计划为空" in result.reason


def test_replan_result_roundtrips_through_dict() -> None:
    plan = _full_plan()
    payload = DecisionPlanner().replan(plan, [StepOutcome("perceive", status="failed")]).to_dict()
    assert set(payload) == {"plan", "reason", "dropped", "added", "kept"}
    assert payload["added"] == ["recover-perceive"]
    assert DecisionPlan.from_dict(payload["plan"]).steps[0].id == "recover-perceive"
