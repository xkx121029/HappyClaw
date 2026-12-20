"""Service: composition of perception, memory, knowledge and reasoning."""

from __future__ import annotations

from happyclaw.infra.cognition.evaluation import (
    BenchmarkReport,
    DimensionScore,
    save_report,
)
from happyclaw.infra.cognition.knowledge import KnowledgeAtom
from happyclaw.infra.cognition.planner import StepOutcome
from happyclaw.infra.cognition.reasoning import Rule
from happyclaw.infra.cognition.registry import Capability, ModuleHealth
from happyclaw.infra.cognition.schema import Modality, Percept
from happyclaw.infra.cognition.service import CognitionService
from happyclaw.infra.utils.paths import PathLayout
from happyclaw.infra.utils.ulid import new_ulid


def _service(tmp_path) -> CognitionService:
    return CognitionService(PathLayout(tmp_path / "home"))


def _benchmark(improvement: float, *, created_at: int) -> BenchmarkReport:
    return BenchmarkReport(
        reasoning=DimensionScore("reasoning", 1.0, 14, 14),
        generalization=DimensionScore("generalization", 1.0, 6, 6),
        improvement=DimensionScore("improvement", improvement, 2, 4),
        overall=0.4 + 0.3 + 0.3 * improvement,
        created_at=created_at,
    )


def test_decay_policy_follows_the_benchmark_trend(tmp_path) -> None:
    service = _service(tmp_path)
    # No baseline yet: the default schedule applies.
    assert service.decay_policy()["max_unseen"] == 3

    save_report(service.paths, _benchmark(1.0, created_at=100))
    save_report(service.paths, _benchmark(0.5, created_at=200))
    policy = service.decay_policy()
    assert policy["max_unseen"] == 5
    assert "回退" in policy["reason"]


def test_learn_keeps_knowledge_longer_when_improvement_regresses(tmp_path) -> None:
    service = _service(tmp_path)
    save_report(service.paths, _benchmark(1.0, created_at=100))
    save_report(service.paths, _benchmark(0.5, created_at=200))

    service.learn(["部署 失败 重试", "部署 失败 回滚"])
    for _ in range(3):
        service.learn(["整理 文档 结构", "整理 文档 大纲"])

    # max_unseen=5 keeps the first batch alive at iteration 4.
    assert any("部署" in atom.statement for atom in service.knowledge())


def test_learn_forgets_stale_knowledge_by_default(tmp_path) -> None:
    service = _service(tmp_path)
    service.learn(["部署 失败 重试", "部署 失败 回滚"])
    for _ in range(3):
        service.learn(["整理 文档 结构", "整理 文档 大纲"])

    # The default threshold of 3 deprecates the first batch at iteration 4.
    assert not any("部署" in atom.statement for atom in service.knowledge())


def _conflicting_atoms() -> list[KnowledgeAtom]:
    return [
        KnowledgeAtom(
            id=new_ulid(),
            statement="需要 扩容",
            kind="derived",
            support=3,
            confidence=0.9,
        ),
        KnowledgeAtom(
            id=new_ulid(),
            statement="不需要 扩容",
            kind="derived",
            support=1,
            confidence=0.6,
        ),
    ]


def test_think_warns_about_conflicting_knowledge(tmp_path) -> None:
    service = _service(tmp_path)
    service.ledger.assert_atoms(_conflicting_atoms())
    result = service.think("是否需要扩容")
    assert any("互相矛盾" in warning for warning in result.warnings)


def test_resolve_conflicts_keeps_the_better_supported_atom(tmp_path) -> None:
    service = _service(tmp_path)
    service.ledger.assert_atoms(_conflicting_atoms())
    resolved = service.resolve_conflicts()
    assert len(resolved) == 1
    assert resolved[0]["kept_statement"] == "需要 扩容"
    assert resolved[0]["dropped_statement"] == "不需要 扩容"
    assert service.knowledge_conflicts() == []


def test_think_snapshots_the_chain_behind_a_conclusion(tmp_path) -> None:
    service = _service(tmp_path)
    result = service.think(
        "排查 磁盘 问题",
        facts=("磁盘 满",),
        rules=(Rule.of("r1", ("磁盘 满",), "磁盘 异常"),),
        goal="磁盘 异常",
    )
    assert result.derived
    proof = service.ledger.proof(result.derived)
    assert proof is not None
    assert proof["goal"] == "磁盘 异常"
    assert proof["premises"] == ["磁盘 满"]
    assert [step["rule_id"] for step in proof["steps"]] == ["r1"]


def test_verify_derived_replays_the_chain(tmp_path) -> None:
    service = _service(tmp_path)
    rules = (Rule.of("r1", ("磁盘 满",), "磁盘 异常"),)
    result = service.think(
        "排查 磁盘 问题", facts=("磁盘 满",), rules=rules, goal="磁盘 异常"
    )
    assert result.derived
    assert service.verify_derived(result.derived, rules).holds is True

    changed = (Rule.of("r1", ("磁盘 满",), "磁盘 正常"),)
    verdict = service.verify_derived(result.derived, changed)
    assert verdict.holds is False
    assert "无法复现" in verdict.detail


def test_revalidate_retires_unsupported_conclusions(tmp_path) -> None:
    service = _service(tmp_path)
    rules = (Rule.of("r1", ("磁盘 满",), "磁盘 异常"),)
    result = service.think(
        "排查 磁盘 问题", facts=("磁盘 满",), rules=rules, goal="磁盘 异常"
    )
    assert result.derived
    report = service.revalidate(())
    assert report["checked"] == 1
    assert [item["id"] for item in report["retired"]] == [result.derived]
    assert service.ledger.list_atoms() == []


def test_think_remembers_a_confident_conclusion(tmp_path) -> None:
    service = _service(tmp_path)
    result = service.think(
        "排查 磁盘 问题",
        facts=("磁盘 满",),
        rules=(Rule.of("r1", ("磁盘 满",), "磁盘 异常"),),
        goal="磁盘 异常",
    )
    assert result.derived
    atoms = {atom.statement: atom for atom in service.ledger.list_atoms()}
    assert atoms["磁盘 异常"].kind == "derived"
    assert atoms["磁盘 异常"].evidence == ("r1",)


def test_think_uses_a_derived_conclusion_only_when_asked(tmp_path) -> None:
    service = _service(tmp_path)
    rules = (
        Rule.of("r1", ("磁盘 满",), "磁盘 异常"),
        Rule.of("r2", ("磁盘 异常",), "需要 清理"),
    )
    service.think("排查 磁盘 问题", facts=("磁盘 满",), rules=rules, goal="磁盘 异常")

    # An inference is not an observation: by default it is not a premise.
    blind = service.think("磁盘 异常 时 是否 需要 清理", rules=rules, goal="需要 清理")
    assert blind.chain is not None and blind.chain["complete"] is False

    aware = service.think(
        "磁盘 异常 时 是否 需要 清理", rules=rules, goal="需要 清理", use_derived=True
    )
    assert aware.chain is not None and aware.chain["complete"] is True
    assert aware.justification is not None
    assert aware.justification["derived"] == ["磁盘 异常"]


def test_think_does_not_remember_a_weak_conclusion(tmp_path) -> None:
    service = _service(tmp_path)
    result = service.think(
        "排查 磁盘 问题",
        facts=("磁盘 满",),
        rules=(Rule.of("r1", ("磁盘 满",), "磁盘 异常", 0.5),),
        goal="磁盘 异常",
    )
    assert result.derived is None
    assert service.ledger.list_atoms() == []


def test_think_can_skip_remembering(tmp_path) -> None:
    service = _service(tmp_path)
    result = service.think(
        "排查 磁盘 问题",
        facts=("磁盘 满",),
        rules=(Rule.of("r1", ("磁盘 满",), "磁盘 异常"),),
        goal="磁盘 异常",
        learn=False,
    )
    assert result.derived is None
    assert service.ledger.list_atoms() == []


def test_plan_resumes_an_unfinished_plan(tmp_path) -> None:
    service = _service(tmp_path)
    first = service.plan("部署 服务 失败 排查")
    stored = service.save_plan(first)
    first_step = first.steps[0].id
    service.track_stored(stored.id, [StepOutcome(step_id=first_step, status="done")])

    resumed = service.plan("部署 新服务 失败")
    assert resumed.resumed_from == stored.id
    assert first_step in resumed.done
    assert all(step.id != first_step for step in resumed.steps)
    # Saving the continuation updates the same plan instead of forking a copy.
    assert service.save_plan(resumed).id == stored.id


def test_plan_can_opt_out_of_resuming(tmp_path) -> None:
    service = _service(tmp_path)
    stored = service.save_plan(service.plan("部署 服务 失败 排查"))
    service.track_stored(
        stored.id, [StepOutcome(step_id=stored.plan.steps[0].id, status="done")]
    )
    fresh = service.plan("部署 新服务 失败", resume=False)
    assert fresh.resumed_from == ""


def test_status_reports_module_health(tmp_path) -> None:
    service = _service(tmp_path)
    status = service.status()
    assert status["modules_ok"] is True
    modules = {item["name"]: item for item in status["capabilities"]}
    assert modules["explainable-reasoning"]["health"]["ok"] is True
    assert modules["episodic-memory"]["health"]["metrics"]["episodes"] == 0
    assert modules["confidence-calibration"]["health"]["metrics"]["factor"] == 1.0


def test_custom_module_is_composed_without_touching_the_service(tmp_path) -> None:
    service = _service(tmp_path)
    service.register_module(
        Capability(
            name="custom-skill",
            version="0.1",
            description="外部能力",
            requires=("episodic-memory",),
            probe=lambda: ModuleHealth(ok=True, detail="ok"),
        )
    )
    modules = {item["name"]: item for item in service.status()["capabilities"]}
    assert modules["custom-skill"]["health"]["ok"] is True
    assert modules["custom-skill"]["missing"] == []


def test_module_with_missing_dependency_is_unhealthy(tmp_path) -> None:
    service = _service(tmp_path)
    service.register_module(
        Capability(name="orphan", version="0.1", description="x", requires=("不存在",))
    )
    status = service.status()
    modules = {item["name"]: item for item in status["capabilities"]}
    assert modules["orphan"]["healthy"] is False
    assert modules["orphan"]["missing"] == ["不存在"]
    assert status["modules_ok"] is False


def test_consolidate_returns_memory_schemas(tmp_path) -> None:
    service = _service(tmp_path)
    for index in range(3):
        service.remember(
            task="部署 服务 失败 排查",
            outcome="端口被占用",
            lessons=("先检查端口占用",),
            success=index < 2,
        )
    result = service.consolidate()
    assert result["delta"] is None
    assert result["memory"]["count"] == 1
    assert result["memory"]["schemas"][0]["samples"] == 3


def test_status_reports_the_decay_policy(tmp_path) -> None:
    service = _service(tmp_path)
    assert service.status()["decay_policy"]["max_unseen"] == 3


def _confident_think(service: CognitionService):
    return service.think(
        "部署 服务 失败",
        facts=("部署 失败",),
        rules=(Rule.of("r1", ("部署 失败",), "需要 回滚"),),
        goal="需要 回滚",
    )


def test_overconfidence_shrinks_stated_confidence(tmp_path) -> None:
    service = _service(tmp_path)
    assert _confident_think(service).confidence == 1.0

    # Four turns that claim certainty and then fail.
    for _ in range(4):
        _confident_think(service)
        service.remember(task="部署 服务 失败", outcome="回滚失败", success=False)

    stats = service.calibration.stats()
    assert stats["samples"] == 4
    assert stats["bias"] > 0.15
    assert stats["factor"] == 0.5
    # The next answer is no longer allowed to claim certainty.
    assert _confident_think(service).confidence == 0.5


def test_calibrated_confidence_is_unchanged(tmp_path) -> None:
    service = _service(tmp_path)
    for _ in range(4):
        _confident_think(service)
        service.remember(task="部署 服务 失败", outcome="回滚成功", success=True)

    stats = service.calibration.stats()
    assert stats["samples"] == 4
    assert stats["bias"] == 0.0
    assert stats["factor"] == 1.0
    assert _confident_think(service).confidence == 1.0


def test_plan_confidence_is_calibrated_too(tmp_path) -> None:
    service = _service(tmp_path)
    for _ in range(4):
        service.plan("部署 服务 失败")
        service.remember(task="部署 服务 失败", outcome="回滚失败", success=False)

    plan = service.plan("部署 服务 失败")
    assert plan.confidence <= 0.5
    assert service.calibration.stats()["samples"] == 4


def test_status_reports_calibration(tmp_path) -> None:
    service = _service(tmp_path)
    calibration = service.status()["calibration"]
    assert calibration["samples"] == 0
    assert calibration["factor"] == 1.0


def test_think_reasons_with_explicit_chain(tmp_path) -> None:
    service = _service(tmp_path)
    result = service.think(
        "判断是否需要扩容",
        facts=("服务器 内存 高", "阈值 已超"),
        rules=(Rule.of("r1", ("服务器 内存 高", "阈值 已超"), "需要 扩容"),),
        goal="需要 扩容",
    )
    assert result.chain is not None
    assert result.chain["complete"] is True
    assert "结论" in result.answer
    assert result.chain["explanation"]
    assert 0.0 < result.confidence <= 1.0


def test_think_justification_names_the_load_bearing_premises(tmp_path) -> None:
    service = _service(tmp_path)
    result = service.think(
        "判断是否需要扩容",
        facts=("服务器 内存 高", "阈值 已超"),
        rules=(Rule.of("r1", ("服务器 内存 高", "阈值 已超"), "需要 扩容"),),
        goal="需要 扩容",
    )
    assert result.justification is not None
    assert result.justification["complete"] is True
    assert result.justification["necessary"] == ["服务器 内存 高", "阈值 已超"]
    assert result.justification["redundant"] == []


def test_think_justification_marks_a_replaceable_premise(tmp_path) -> None:
    service = _service(tmp_path)
    result = service.think(
        "判断是否需要扩容",
        facts=("服务器 内存 高", "阈值 已超", "值班 在线"),
        rules=(
            Rule.of("r1", ("服务器 内存 高", "阈值 已超"), "需要 扩容"),
            Rule.of("r2", ("值班 在线",), "需要 扩容"),
        ),
        goal="需要 扩容",
    )
    assert result.justification is not None
    # The chain cites r1's premises, but r2 reaches the goal without them.
    assert result.justification["necessary"] == []
    assert set(result.justification["redundant"]) == {"服务器 内存 高", "阈值 已超"}


def test_think_merges_percepts_and_transfers_lessons(tmp_path) -> None:
    service = _service(tmp_path)
    service.remember(
        task="部署 服务 失败 排查",
        outcome="端口被占用",
        lessons=("先检查端口占用",),
    )
    result = service.think(
        "部署 新服务 失败",
        percepts=[
            Percept(id="p1", modality=Modality.TEXT, content="日志显示端口被占用"),
            Percept(id="p2", modality=Modality.IMAGE, content="监控截图显示端口占用"),
        ],
    )
    assert result.context["coverage"] == {"text": 1, "image": 1}
    assert "先检查端口占用" in result.answer
    assert result.memory["lessons"] == ["先检查端口占用"]
    assert result.warnings == ()


def test_think_uses_cross_modal_facts_as_premises(tmp_path) -> None:
    service = _service(tmp_path)
    result = service.think(
        "判断监控是否一致",
        percepts=[
            Percept(id="p1", modality=Modality.TEXT, content="服务器 内存 告警"),
            Percept(id="p2", modality=Modality.IMAGE, content="监控截图：服务器 内存 98%"),
        ],
        rules=(Rule.of("r1", ("「内存」同时出现在 text 与 image",), "多模态一致"),),
        goal="多模态一致",
    )
    assert result.context["facts"]
    assert result.chain is not None
    assert result.chain["complete"] is True
    assert result.chain["steps"][0]["rule_id"] == "r1"


def test_plan_uses_cross_modal_facts_as_premises(tmp_path) -> None:
    service = _service(tmp_path)
    plan = service.plan(
        "判断监控是否一致",
        percepts=[
            Percept(id="p1", modality=Modality.TEXT, content="服务器 内存 告警"),
            Percept(id="p2", modality=Modality.IMAGE, content="监控截图：服务器 内存 98%"),
        ],
        rules=(Rule.of("r1", ("「内存」同时出现在 text 与 image",), "多模态一致"),),
        goal="多模态一致",
    )
    ids = [step.id for step in plan.steps]
    assert "verify" in ids
    assert plan.warnings == ()


def test_learn_makes_knowledge_available_to_think(tmp_path) -> None:
    service = _service(tmp_path)
    delta = service.learn(["部署 失败 重试 日志", "部署 失败 回滚 日志"])
    assert delta.added

    result = service.think("部署 失败 怎么办")
    statements = [item["statement"] for item in result.knowledge]
    assert any("部署 失败" in statement for statement in statements)


def test_benchmark_keeps_real_memory_clean(tmp_path) -> None:
    service = _service(tmp_path)
    report = service.benchmark()
    assert report.reasoning.score == 1.0
    assert report.generalization.score == 1.0
    assert service.status()["memory"]["episodes"] == 0

    benchmark_files = list(
        (service.paths.root / "cognition" / "benchmarks").glob("benchmark-*.json")
    )
    assert benchmark_files


def test_benchmark_history_and_memory_listing(tmp_path) -> None:
    service = _service(tmp_path)
    service.remember(task="部署 服务 失败 排查", outcome="端口被占用", lessons=("先检查端口占用",))
    episodes = service.memory_episodes(limit=10)
    assert len(episodes) == 1
    assert episodes[0]["task"] == "部署 服务 失败 排查"

    assert service.benchmark_history() == []
    service.benchmark()
    history = service.benchmark_history(limit=5)
    assert len(history) == 1
    assert history[0]["reasoning"]["score"] == 1.0


def test_benchmark_trend_needs_two_runs(tmp_path) -> None:
    service = _service(tmp_path)
    assert service.benchmark_trend() is None
    service.benchmark()
    assert service.benchmark_trend() is None

    service.benchmark()
    trend = service.benchmark_trend()
    assert trend is not None
    assert trend["regressed"] is False
    assert {item["dimension"] for item in trend["dimensions"]} == {
        "reasoning",
        "generalization",
        "improvement",
    }
    assert trend["current_at"] >= trend["previous_at"]


def test_status_lists_capabilities(tmp_path) -> None:
    status = _service(tmp_path).status()
    names = {item["name"] for item in status["capabilities"]}
    assert {
        "multimodal-fusion",
        "episodic-memory",
        "knowledge-induction",
        "explainable-reasoning",
        "cognitive-benchmark",
    } <= names


def test_plan_uses_memory_and_knowledge(tmp_path) -> None:
    service = _service(tmp_path)
    service.remember(
        task="部署 服务 失败 排查",
        outcome="端口被占用",
        lessons=("先检查端口占用",),
    )
    service.learn(["部署 失败 重试 日志", "部署 失败 回滚 日志"])

    plan = service.plan("部署 新服务 失败")
    ids = [step.id for step in plan.steps]
    assert "recall" in ids
    assert "ground" in ids
    assert ids[-2:] == ["execute", "record"]
    assert plan.confidence > 0.5


def test_plan_reuses_the_procedure_of_a_finished_plan(tmp_path) -> None:
    service = _service(tmp_path)
    service.remember(
        task="部署 服务 失败 排查",
        outcome="端口被占用",
        lessons=("先检查端口占用",),
    )
    stored = service.save_plan(service.plan("部署 服务 失败 排查"))
    service.track_stored(
        stored.id, [StepOutcome(step.id) for step in stored.plan.steps]
    )

    plan = service.plan("部署 新服务 失败")
    reuse = next(step for step in plan.steps if step.id == "reuse")
    assert reuse.evidence == (stored.id,)
    assert "部署 服务 失败 排查" in reuse.action
    # The transferred procedure is the evidence step, not "execute/record".
    assert "复用历史经验" in reuse.rationale

    # Opting out keeps the plan free of procedure transfer.
    without = service.plan("部署 新服务 失败", use_plans=False)
    assert all(step.id != "reuse" for step in without.steps)


def test_plan_cites_journal_risks_when_causal_is_on(tmp_path) -> None:
    from happyclaw.infra.cognition.causal_journal import CausalObservation

    service = _service(tmp_path)
    service.causal_journal.record(
        [CausalObservation("工具 shell", "任务失败", 10.0, 20.0) for _ in range(3)]
    )

    plan = service.plan("部署 新服务", use_causal=True)
    risk = next(step for step in plan.steps if step.id == "risk")
    assert "工具 shell" in risk.rationale

    without = service.plan("部署 新服务", use_causal=False)
    assert all(step.id != "risk" for step in without.steps)


def test_repeated_lessons_become_knowledge(tmp_path) -> None:
    service = _service(tmp_path)
    service.remember(
        task="部署 服务 失败 排查",
        outcome="端口被占用",
        lessons=("先检查端口占用",),
    )
    # One success is an anecdote, not knowledge.
    assert all(atom.kind != "lesson" for atom in service.knowledge())

    service.remember(
        task="部署 服务 失败 排查",
        outcome="端口被占用",
        lessons=("先检查端口占用",),
    )
    lessons = [atom for atom in service.knowledge() if atom.kind == "lesson"]
    assert len(lessons) == 1
    assert "先检查端口占用" in lessons[0].statement
    assert "部署 服务 失败 排查" in lessons[0].statement
    assert lessons[0].support == 2
    assert lessons[0].confidence > 0.5

    # The atom is retrievable for a similar task, so it can become a premise.
    hits = service.relevant_knowledge("部署 新服务 失败")
    assert any("先检查端口占用" in atom.statement for atom in hits)


def test_failed_episodes_do_not_promote_lessons(tmp_path) -> None:
    service = _service(tmp_path)
    for _ in range(2):
        service.remember(
            task="部署 服务 失败 排查",
            outcome="端口被占用",
            lessons=("先检查端口占用",),
            success=False,
        )
    assert all(atom.kind != "lesson" for atom in service.knowledge())


def test_causal_explain_returns_the_root_chain(tmp_path) -> None:
    service = _service(tmp_path)
    observations = [
        {"cause": "内存 泄漏", "effect": "服务 重启", "cause_ts": 1, "effect_ts": 2}
        for _ in range(3)
    ] + [
        {"cause": "服务 重启", "effect": "请求 失败", "cause_ts": 2, "effect_ts": 3}
        for _ in range(3)
    ]
    result = service.causal(
        observations, cause="请求 失败", query="explain", effect="请求 失败"
    )
    assert result["query"] == "explain"
    path = result["result"]["path"]
    assert path["cause"] == "内存 泄漏"
    assert len(path["steps"]) == 2


def test_causal_counterfactual_reports_necessity(tmp_path) -> None:
    service = _service(tmp_path)
    observations = [
        {"cause": "内存 泄漏", "effect": "服务 重启", "cause_ts": 1, "effect_ts": 2}
        for _ in range(3)
    ] + [
        {"cause": "服务 重启", "effect": "请求 失败", "cause_ts": 2, "effect_ts": 3}
        for _ in range(3)
    ]
    result = service.causal(
        observations, cause="内存 泄漏", query="counterfactual", effect="请求 失败"
    )
    assert result["result"]["supported"] is True
    assert result["result"]["necessary"] is True
    assert "必要条件" in result["result"]["explanation"]


def test_causal_from_journal_counterfactual_is_empty_but_shaped(tmp_path) -> None:
    service = _service(tmp_path)
    result = service.causal_from_journal(
        cause="内存 泄漏", query="counterfactual", effect="请求 失败"
    )
    assert result["result"]["supported"] is False
    assert result["result"]["necessary"] is False
    assert result["result"]["alternative"] is None


def test_causal_from_journal_explains_even_when_empty(tmp_path) -> None:
    service = _service(tmp_path)
    result = service.causal_from_journal(
        cause="任务失败", query="explain", effect="任务失败"
    )
    assert result["result"]["path"] is None
    assert "因果日志为空" in result["note"]


def test_failed_plan_is_remembered_as_a_warning(tmp_path) -> None:
    service = _service(tmp_path)
    plan = service.plan("部署 服务 失败 排查")
    stored = service.save_plan(plan)
    outcomes = [
        StepOutcome(step_id=step.id, status="failed" if step.id == "execute" else "done")
        for step in plan.steps
    ]
    service.track_stored(stored.id, outcomes)
    service.track_stored(stored.id, outcomes)

    episodes = [
        episode
        for episode in service.memory.list_episodes(limit=100)
        if "plan" in episode.tags
    ]
    assert len(episodes) == 1
    assert episodes[0].success is False
    assert "failed" in episodes[0].tags
    assert any("失败" in lesson for lesson in episodes[0].lessons)
    # The warning reaches the next similar task.
    assert any("失败" in lesson for lesson in service.transfer("部署 新服务 失败").lessons)


def test_relevant_knowledge_prefers_fresh_evidence(tmp_path) -> None:
    paths = PathLayout(tmp_path / "home")
    now = 1_800_000_000
    old = CognitionService(paths, clock=lambda: now - 60 * 86400)
    old.ledger.assert_atoms(
        [
            KnowledgeAtom(
                id="",
                statement="部署 失败 排查",
                kind="pattern",
                support=1,
                confidence=0.8,
            )
        ]
    )
    fresh = CognitionService(paths, clock=lambda: now)
    fresh.ledger.assert_atoms(
        [
            KnowledgeAtom(
                id="",
                statement="排查 部署 失败",
                kind="pattern",
                support=1,
                confidence=0.8,
            )
        ]
    )

    hits = fresh.relevant_knowledge("部署 失败 排查")
    assert [atom.statement for atom in hits] == ["排查 部署 失败", "部署 失败 排查"]


def test_think_uses_learned_knowledge_as_premises(tmp_path) -> None:
    service = _service(tmp_path)
    service.learn(["部署 失败 重试 日志", "部署 失败 回滚 日志"])
    atoms = service.relevant_knowledge("部署 失败")
    assert atoms
    statement = atoms[0].statement

    result = service.think(
        "部署 失败",
        rules=(Rule.of("r1", (statement,), "需要 复盘", 0.9),),
        goal="需要 复盘",
    )
    assert result.chain is not None
    assert result.chain["complete"] is True
    assert result.chain["steps"][0]["rule_id"] == "r1"
    # The atom's own confidence caps the chain.
    assert result.chain["confidence"] <= atoms[0].confidence + 1e-9


def test_think_can_ignore_learned_knowledge(tmp_path) -> None:
    service = _service(tmp_path)
    service.learn(["部署 失败 重试 日志", "部署 失败 回滚 日志"])
    statement = service.relevant_knowledge("部署 失败")[0].statement

    result = service.think(
        "部署 失败",
        rules=(Rule.of("r1", (statement,), "需要 复盘", 0.9),),
        goal="需要 复盘",
        use_knowledge=False,
    )
    assert result.chain is not None
    assert result.chain["complete"] is False


def test_plan_uses_learned_knowledge_as_premises(tmp_path) -> None:
    service = _service(tmp_path)
    service.learn(["部署 失败 重试 日志", "部署 失败 回滚 日志"])
    statement = service.relevant_knowledge("部署 失败")[0].statement

    plan = service.plan(
        "部署 失败",
        rules=(Rule.of("r1", (statement,), "需要 复盘", 0.9),),
        goal="需要 复盘",
    )
    ids = [step.id for step in plan.steps]
    assert ids[0] == "ground"
    # The chain is complete, so the verify step confirms it instead of asking
    # for missing premises.
    verify = next(step for step in plan.steps if step.id == "verify")
    assert verify.action.startswith("验证推理链")
    assert plan.gaps == ()


def test_think_warns_about_contradictory_conclusions(tmp_path) -> None:
    service = _service(tmp_path)
    result = service.think(
        "扩容 判断",
        facts=("服务器 内存 高",),
        rules=(
            Rule.of("r1", ("服务器 内存 高",), "需要 扩容"),
            Rule.of("r2", ("服务器 内存 高",), "不需要 扩容"),
        ),
        goal="需要 扩容",
    )
    assert result.chain is not None
    assert result.chain["contradictions"] == [["不需要 扩容", "需要 扩容"]]
    assert any("自相矛盾" in warning for warning in result.warnings)


def test_think_reports_missing_premises(tmp_path) -> None:
    service = _service(tmp_path)
    result = service.think(
        "判断是否需要扩容",
        facts=("服务器 内存 高",),
        rules=(Rule.of("r1", ("服务器 内存 高", "阈值 已超"), "需要 扩容", 0.9),),
        goal="需要 扩容",
    )
    assert result.chain is not None
    assert result.chain["complete"] is False
    assert result.gaps[0]["missing"] == ["阈值 已超"]
    assert result.gaps[0]["rule_id"] == "r1"
    assert any("还缺前提" in warning for warning in result.warnings)


def test_think_has_no_gaps_when_chain_completes(tmp_path) -> None:
    service = _service(tmp_path)
    result = service.think(
        "判断是否需要扩容",
        facts=("服务器 内存 高", "阈值 已超"),
        rules=(Rule.of("r1", ("服务器 内存 高", "阈值 已超"), "需要 扩容"),),
        goal="需要 扩容",
    )
    assert result.chain is not None and result.chain["complete"] is True
    assert result.gaps == ()


def test_plan_includes_a_gap_step(tmp_path) -> None:
    service = _service(tmp_path)
    plan = service.plan(
        "扩容",
        facts=("服务器 内存 高",),
        rules=(Rule.of("r1", ("服务器 内存 高", "阈值 已超"), "需要 扩容", 0.9),),
        goal="需要 扩容",
    )
    assert plan.steps[0].id == "verify"
    assert "阈值 已超" in plan.steps[0].rationale
    assert plan.gaps and plan.gaps[0].missing == ("阈值 已超",)


def test_replan_cites_lessons_transferred_from_similar_tasks(tmp_path) -> None:
    service = _service(tmp_path)
    service.remember(
        task="部署 服务 失败 排查",
        outcome="端口被占用",
        lessons=("先检查端口占用",),
    )
    plan = service.plan("部署 新服务 失败")
    result = service.replan(plan, [StepOutcome("execute", status="failed")])
    repair = next(step for step in result.plan.steps if step.id == "recover-execute")
    assert "先检查端口占用" in repair.rationale
    assert result.added == ("recover-execute",)


def test_replan_prefers_explicit_lessons_over_memory(tmp_path) -> None:
    service = _service(tmp_path)
    service.remember(
        task="部署 服务 失败 排查",
        outcome="端口被占用",
        lessons=("先检查端口占用",),
    )
    plan = service.plan("部署 新服务 失败")
    result = service.replan(
        plan, [StepOutcome("execute", status="failed")], lessons=("改用蓝绿发布",)
    )
    repair = next(step for step in result.plan.steps if step.id == "recover-execute")
    assert "改用蓝绿发布" in repair.rationale
    assert "先检查端口占用" not in repair.rationale


def _capacity_rule() -> Rule:
    return Rule.of("r1", ("现有 数据", "集群 余量"), "需要 扩容", 0.9)


def test_think_records_an_unresolved_gap_as_a_question(tmp_path) -> None:
    service = _service(tmp_path)
    result = service.think(
        "推导", facts=("现有 数据",), rules=(_capacity_rule(),), goal="需要 扩容"
    )

    assert result.chain is not None and result.chain["complete"] is False
    assert len(result.questions) == 1
    open_items = service.open_questions()
    assert [item["goal"] for item in open_items] == ["需要 扩容"]
    assert open_items[0]["missing"] == ["集群 余量"]
    assert open_items[0]["status"] == "open"


def test_learning_closes_the_question_it_answers(tmp_path) -> None:
    service = _service(tmp_path)
    service.think("推导", facts=("现有 数据",), rules=(_capacity_rule(),), goal="需要 扩容")

    service.learn(("集群 余量 不足", "集群 余量 报警", "集群 余量 检查"))

    assert service.open_questions() == []
    resolved = service.resolved_questions()
    assert [item["missing"] for item in resolved] == [["集群 余量"]]
    assert resolved[0]["resolved_by"], "补齐的前提必须点名来源原子"
    # The rules that asked the question are replayed: coverage plus derivation.
    assert resolved[0]["reproduced"] is True
    assert resolved[0]["confidence"] == 0.9
    # The reproduced conclusion is stored as knowledge with its proof snapshot.
    derived = next(
        atom
        for atom in service.knowledge()
        if atom.kind == "derived" and atom.statement == "需要 扩容"
    )
    assert service.ledger.proof(derived.id) is not None
    assert service.verify_derived(derived.id, (_capacity_rule(),)).holds is True


def test_unrelated_learning_leaves_the_question_open(tmp_path) -> None:
    service = _service(tmp_path)
    service.think("推导", facts=("现有 数据",), rules=(_capacity_rule(),), goal="需要 扩容")

    service.learn(("文档 版本 过旧", "文档 版本 缺失", "文档 版本 冲突"))

    assert len(service.open_questions()) == 1
    assert service.resolved_questions() == []


def test_a_stated_fact_closes_the_question_on_the_next_turn(tmp_path) -> None:
    service = _service(tmp_path)
    service.think("推导", facts=("现有 数据",), rules=(_capacity_rule(),), goal="需要 扩容")

    result = service.think(
        "再推导",
        facts=("现有 数据", "集群 余量"),
        rules=(_capacity_rule(),),
        goal="需要 扩容",
    )

    assert result.chain is not None and result.chain["complete"] is True
    assert service.open_questions() == []
    assert len(service.resolved_questions()) == 1


def test_learn_false_does_not_record_questions(tmp_path) -> None:
    service = _service(tmp_path)
    result = service.think(
        "推导",
        facts=("现有 数据",),
        rules=(_capacity_rule(),),
        goal="需要 扩容",
        learn=False,
    )

    assert result.questions == ()
    assert service.questions.stats()["total"] == 0


def test_learn_induces_rules_from_documents(tmp_path) -> None:
    service = _service(tmp_path)
    assert service.rule_book.rules() == []

    service.learn(("如果 磁盘 满 那么 写入 失败", "如果 磁盘 满 那么 写入 失败。"))

    rules = service.rule_book.rules()
    assert [(rule.premises, rule.conclusion) for rule in rules] == [
        (("磁盘 满",), "写入 失败")
    ]
    assert service.status()["rules"]["usable"] == 1


def test_learned_rules_are_opt_in(tmp_path) -> None:
    service = _service(tmp_path)
    service.learn(("如果 磁盘 满 那么 写入 失败", "如果 磁盘 满 那么 写入 失败。"))

    without = service.think("推导", facts=("磁盘 满",), goal="写入 失败")
    assert without.chain is not None and without.chain["complete"] is False

    with_rules = service.think(
        "推导", facts=("磁盘 满",), goal="写入 失败", use_learned_rules=True
    )
    assert with_rules.chain is not None and with_rules.chain["complete"] is True
    assert "learned-" in " ".join(
        step["rule_id"] for step in with_rules.chain["steps"]
    )


def test_plan_can_use_learned_rules(tmp_path) -> None:
    service = _service(tmp_path)
    service.learn(("如果 磁盘 满 那么 写入 失败", "如果 磁盘 满 那么 写入 失败。"))

    plan = service.plan(
        "排查 磁盘 写入", facts=("磁盘 满",), goal="写入 失败", use_learned_rules=True
    )
    # A complete chain produces a "verify the chain" step, not "fill the gaps".
    verify = next(step for step in plan.steps if step.id == "verify")
    assert verify.action.startswith("验证推理链")


def test_ingest_learns_modality_trust_from_stale_conflicts(tmp_path) -> None:
    service = _service(tmp_path)
    service.ingest(
        [
            Percept(
                id="t1",
                modality=Modality.TEXT,
                content="内存 使用率 98",
                created_at=1000,
            ),
            Percept(
                id="i1",
                modality=Modality.IMAGE,
                content="内存 使用率 62",
                created_at=100,
            ),
        ]
    )

    trust = service.modality_trust()
    assert trust["stats"]["adjusted"] == 1
    assert trust["effective"]["image"] == 0.72
    assert trust["effective"]["text"] == 1.0
    assert service.status()["modality_trust"]["adjusted"] == 1
