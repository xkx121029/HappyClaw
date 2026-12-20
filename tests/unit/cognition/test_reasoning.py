"""Reasoning: explainable chains, confidence propagation and causality."""

from __future__ import annotations

from happyclaw.infra.cognition.reasoning import (
    CausalModel,
    Fact,
    Gap,
    ReasoningEngine,
    Rule,
)


def _engine() -> ReasoningEngine:
    return ReasoningEngine(
        [Fact.of("下雨")],
        [
            Rule.of("r1", ("下雨",), "地面湿"),
            Rule.of("r2", ("地面湿",), "路滑", 0.9, "湿地面摩擦系数下降"),
        ],
    )


def test_chain_reaches_goal_and_explains() -> None:
    chain = _engine().query("路滑")
    assert chain.complete is True
    assert chain.conclusion == "路滑"
    assert [step.rule_id for step in chain.steps] == ["r1", "r2"]
    assert chain.confidence == 0.9
    text = chain.explain()
    assert "r1" in text and "r2" in text
    assert "因为" in text
    assert "摩擦系数" in text


def test_unknown_goal_is_incomplete() -> None:
    chain = _engine().query("下雪")
    assert chain.complete is False
    assert chain.steps == ()
    assert chain.confidence == 0.0


def test_justification_separates_necessary_from_redundant() -> None:
    engine = ReasoningEngine(
        [Fact.of("磁盘 满"), Fact.of("磁盘 告警"), Fact.of("值班 在线")],
        [
            Rule.of("r1", ("磁盘 满",), "磁盘 异常"),
            Rule.of("r2", ("磁盘 告警", "磁盘 异常"), "需要 清理"),
            Rule.of("r3", ("值班 在线", "磁盘 异常"), "需要 清理"),
        ],
    )
    justification = engine.justification("需要 清理")
    assert justification.complete is True
    # Dropping 磁盘 满 breaks the only route to 磁盘 异常.
    assert justification.necessary == ("磁盘 满",)
    # 磁盘 告警 is cited by the chain but r3 still reaches the goal without it.
    assert justification.redundant == ("磁盘 告警",)
    assert "必要前提" in justification.explain()
    assert "可省略前提" in justification.explain()


def test_justification_reports_a_given_goal() -> None:
    justification = _engine().justification("下雨")
    assert justification.complete is True
    assert justification.given is True
    assert justification.necessary == ()
    assert "已知事实" in justification.explain()


def test_justification_marks_an_inferred_premise() -> None:
    engine = ReasoningEngine(
        [Fact.of("磁盘 异常", source="derived")],
        [Rule.of("r1", ("磁盘 异常",), "需要 清理")],
    )
    justification = engine.justification("需要 清理")
    assert justification.necessary == ("磁盘 异常",)
    assert justification.derived == ("磁盘 异常",)
    assert "推断前提" in justification.explain()


def test_justification_of_a_derived_goal_is_not_an_observation() -> None:
    engine = ReasoningEngine([Fact.of("磁盘 异常", source="derived")])
    justification = engine.justification("磁盘 异常")
    assert justification.given is True
    assert justification.derived == ("磁盘 异常",)
    assert "此前推出的结论" in justification.explain()


def test_justification_of_an_underivable_goal_is_incomplete() -> None:
    justification = _engine().justification("下雪")
    assert justification.complete is False
    assert justification.necessary == ()
    assert "无法推出" in justification.explain()


def test_confidence_is_the_weakest_link() -> None:
    engine = ReasoningEngine(
        [Fact.of("监控 告警", confidence=0.8), Fact.of("值班 在线", confidence=0.5)],
        [Rule.of("r1", ("监控 告警", "值班 在线"), "已 处置", 0.9)],
    )
    chain = engine.query("已 处置")
    assert chain.complete is True
    assert abs(chain.confidence - 0.45) < 1e-9


def test_cyclic_rules_terminate() -> None:
    engine = ReasoningEngine(
        [Fact.of("a")],
        [Rule.of("r1", ("a",), "b"), Rule.of("r2", ("b",), "a")],
    )
    chain = engine.query("b")
    assert chain.complete is True
    assert [step.rule_id for step in chain.steps] == ["r1"]


def test_causal_edges_intervention_and_counterfactual() -> None:
    model = CausalModel(min_support=2)
    for _ in range(3):
        model.observe("内存 泄漏", "服务 重启", cause_ts=1, effect_ts=2)
    for _ in range(3):
        model.observe("服务 重启", "请求 失败", cause_ts=2, effect_ts=3)
    # One reversed observation weakens the first edge.
    model.observe("内存 泄漏", "服务 重启", cause_ts=5, effect_ts=4)

    edges = {f"{edge.cause}->{edge.effect}": edge for edge in model.build()}
    assert edges["内存 泄漏->服务 重启"].strength < 1.0
    assert edges["服务 重启->请求 失败"].strength == 1.0
    assert [edge.cause for edge in model.causes_of("请求 失败")] == ["服务 重启"]

    result = model.intervene("内存 泄漏")
    effects = {item["effect"]: item["strength"] for item in result["effects"]}
    assert "服务 重启" in effects
    assert "请求 失败" in effects
    assert effects["请求 失败"] <= effects["服务 重启"]

    assert model.counterfactual("内存 泄漏", "请求 失败") is True
    assert model.counterfactual("请求 失败", "内存 泄漏") is False


def test_counterfactual_reports_a_necessary_cause() -> None:
    model = CausalModel(min_support=2)
    for _ in range(3):
        model.observe("内存 泄漏", "服务 重启", cause_ts=1, effect_ts=2)
        model.observe("服务 重启", "请求 失败", cause_ts=2, effect_ts=3)

    detail = model.counterfactual_detail("内存 泄漏", "请求 失败")
    assert detail.reachable is True
    # Removing the only route leaves the failure unexplained.
    assert detail.necessary is True
    assert detail.alternative is None
    assert detail.strength_without == 0.0
    assert "必要条件" in detail.explain()
    assert detail.to_dict()["necessary"] is True


def test_counterfactual_reports_an_alternative_route() -> None:
    model = CausalModel(min_support=2)
    for _ in range(3):
        model.observe("内存 泄漏", "服务 重启", cause_ts=1, effect_ts=2)
        model.observe("服务 重启", "请求 失败", cause_ts=2, effect_ts=3)
        model.observe("磁盘 满", "请求 失败", cause_ts=1, effect_ts=3)

    detail = model.counterfactual_detail("内存 泄漏", "请求 失败")
    assert detail.reachable is True
    # A second root still explains the failure, so the leak is not necessary.
    assert detail.necessary is False
    assert detail.alternative is not None
    assert detail.alternative.cause == "磁盘 满"
    assert detail.strength_without > 0
    assert "不是必要条件" in detail.explain()


def test_counterfactual_without_a_chain_is_not_supported() -> None:
    model = CausalModel(min_support=2)
    for _ in range(3):
        model.observe("内存 泄漏", "服务 重启", cause_ts=1, effect_ts=2)

    detail = model.counterfactual_detail("磁盘 满", "请求 失败")
    assert detail.reachable is False
    assert detail.necessary is False
    assert "反事实不成立" in detail.explain()


def test_causal_min_support_filters_noise() -> None:
    model = CausalModel(min_support=3)
    model.observe("a", "b", cause_ts=1, effect_ts=2)
    model.observe("a", "b", cause_ts=1, effect_ts=2)
    assert model.build() == []


def test_causal_risks_report_what_precedes_failure() -> None:
    model = CausalModel(min_support=2)
    for _ in range(3):
        model.observe("工具 shell", "任务失败", cause_ts=1, effect_ts=2)
    for _ in range(3):
        model.observe("工具 read", "任务成功", cause_ts=1, effect_ts=2)

    risks = model.risks()
    assert [edge.cause for edge in risks] == ["工具 shell"]
    assert risks[0].effect == "任务失败"
    assert risks[0].strength == 1.0


def test_causal_risks_respect_the_strength_threshold() -> None:
    model = CausalModel(min_support=1)
    # Half the time the tool is followed by failure → strength 0.5.
    model.observe("工具 a", "任务失败", cause_ts=1, effect_ts=2)
    model.observe("工具 a", "任务成功", cause_ts=1, effect_ts=2)

    assert model.risks() == []
    assert [edge.cause for edge in model.risks(min_strength=0.4)] == ["工具 a"]


def test_causal_risks_are_capped() -> None:
    model = CausalModel(min_support=1)
    for name in ("工具 a", "工具 b", "工具 c"):
        model.observe(name, "任务失败", cause_ts=1, effect_ts=2)
    assert len(model.risks(limit=2)) == 2


def test_causal_explain_returns_the_strongest_chain() -> None:
    model = CausalModel(min_support=2)
    for _ in range(3):
        model.observe("内存 泄漏", "服务 重启", cause_ts=1, effect_ts=2)
    for _ in range(3):
        model.observe("服务 重启", "请求 失败", cause_ts=2, effect_ts=3)

    path = model.explain("请求 失败")
    assert path is not None
    assert path.cause == "内存 泄漏"
    assert [edge.effect for edge in path.steps] == ["服务 重启", "请求 失败"]
    assert abs(path.strength - 1.0) < 1e-9
    assert "最强因果链" in path.explain()
    assert path.to_dict()["cause"] == "内存 泄漏"


def test_causal_explain_prefers_the_shorter_chain_on_a_tie() -> None:
    model = CausalModel(min_support=1)
    for _ in range(3):
        model.observe("a", "b", cause_ts=1, effect_ts=2)
        model.observe("b", "c", cause_ts=2, effect_ts=3)
        model.observe("a", "c", cause_ts=1, effect_ts=3)

    path = model.explain("c")
    assert path is not None
    # Both root paths are 0.5, so the simpler one wins.
    assert len(path.steps) == 1
    assert path.cause == "a"


def test_causal_explain_returns_none_without_evidence() -> None:
    model = CausalModel(min_support=2)
    assert model.explain("不存在") is None
    model.observe("a", "b", cause_ts=1, effect_ts=2)
    assert model.explain("b") is None  # below min_support


def test_causal_explain_respects_max_depth() -> None:
    model = CausalModel(min_support=1)
    model.observe("a", "b", cause_ts=1, effect_ts=2)
    model.observe("b", "c", cause_ts=2, effect_ts=3)

    shallow = model.explain("c", max_depth=1)
    assert shallow is not None
    assert shallow.cause == "b"
    assert len(shallow.steps) == 1


def test_causal_explain_terminates_on_cycles() -> None:
    model = CausalModel(min_support=1)
    model.observe("a", "b", cause_ts=1, effect_ts=2)
    model.observe("b", "a", cause_ts=2, effect_ts=3)

    path = model.explain("a")
    assert path is not None
    assert path.cause == "b"
    assert len(path.steps) == 1


def test_engine_reports_contradictory_conclusions() -> None:
    engine = ReasoningEngine(
        [Fact.of("服务器 内存 高")],
        [
            Rule.of("r1", ("服务器 内存 高",), "需要 扩容"),
            Rule.of("r2", ("服务器 内存 高",), "不需要 扩容"),
        ],
    )
    chain = engine.query("需要 扩容")
    assert chain.complete is True
    assert chain.contradictions == (("不需要 扩容", "需要 扩容"),)
    assert "自相矛盾" in chain.explain()
    assert chain.to_dict()["contradictions"] == [["不需要 扩容", "需要 扩容"]]


def test_engine_reports_no_contradiction_when_consistent() -> None:
    engine = ReasoningEngine(
        [Fact.of("服务器 内存 高")],
        [Rule.of("r1", ("服务器 内存 高",), "需要 扩容")],
    )
    assert engine.query("需要 扩容").contradictions == ()
    assert engine.contradictions() == ()


def test_engine_detects_english_negation() -> None:
    engine = ReasoningEngine(
        [Fact.of("disk full")],
        [
            Rule.of("r1", ("disk full",), "scale out"),
            Rule.of("r2", ("disk full",), "not scale out"),
        ],
    )
    assert engine.query("scale out").contradictions == (("not scale out", "scale out"),)


def test_engine_detects_mid_sentence_negation() -> None:
    engine = ReasoningEngine(
        [Fact.of("磁盘 满")],
        [
            Rule.of("r1", ("磁盘 满",), "写入 失败"),
            Rule.of("r2", ("磁盘 满",), "写入 不会 失败"),
        ],
    )
    assert engine.query("写入 失败").contradictions == (("写入 不会 失败", "写入 失败"),)


def test_engine_detects_prefixed_token_negation() -> None:
    engine = ReasoningEngine(
        [Fact.of("部署 完成")],
        [
            Rule.of("r1", ("部署 完成",), "服务 启动"),
            Rule.of("r2", ("部署 完成",), "服务 未启动"),
        ],
    )
    assert engine.query("服务 启动").contradictions == (("服务 启动", "服务 未启动"),)


def test_engine_reports_contradictions_even_when_goal_is_missing() -> None:
    engine = ReasoningEngine(
        [Fact.of("服务器 内存 高")],
        [
            Rule.of("r1", ("服务器 内存 高",), "需要 扩容"),
            Rule.of("r2", ("服务器 内存 高",), "不需要 扩容"),
        ],
    )
    chain = engine.query("需要 缩容")
    assert chain.complete is False
    assert chain.contradictions == (("不需要 扩容", "需要 扩容"),)


def test_gaps_report_missing_premises() -> None:
    engine = ReasoningEngine(
        [Fact.of("服务器 内存 高")],
        [Rule.of("r1", ("服务器 内存 高", "阈值 已超"), "需要 扩容", 0.9)],
    )
    gaps = engine.gaps("需要 扩容")
    assert len(gaps) == 1
    gap = gaps[0]
    assert gap.goal == "需要 扩容"
    assert gap.missing == ("阈值 已超",)
    assert gap.rule_id == "r1"
    assert abs(gap.confidence - 0.9) < 1e-9
    assert "阈值 已超" in gap.explain()


def test_gaps_empty_when_goal_is_already_derivable() -> None:
    assert _engine().gaps("路滑") == ()
    assert _engine().gaps("下雨") == ()
    assert _engine().gaps("") == ()
    assert _engine().gaps("下雪") == ()


def test_gaps_rank_the_cheapest_route_first() -> None:
    engine = ReasoningEngine(
        [Fact.of("a")],
        [
            Rule.of("r1", ("a", "b", "c"), "目标"),
            Rule.of("r2", ("a", "d"), "目标"),
        ],
    )
    gaps = engine.gaps("目标")
    assert [gap.rule_id for gap in gaps] == ["r2", "r1"]
    assert gaps[0].missing == ("d",)


def test_gaps_explain_why_a_premise_is_missing() -> None:
    engine = ReasoningEngine(
        [Fact.of("a")],
        [Rule.of("r1", ("a", "b"), "目标"), Rule.of("r2", ("c",), "b")],
    )
    gap = engine.gaps("目标")[0]
    assert gap.missing == ("b",)
    assert gap.deeper
    assert gap.deeper[0].goal == "b"
    assert gap.deeper[0].missing == ("c",)
    assert "「c」" in gap.explain()


def test_gaps_terminate_on_cyclic_rules() -> None:
    engine = ReasoningEngine([], [Rule.of("r1", ("b",), "a"), Rule.of("r2", ("a",), "b")])
    gaps = engine.gaps("a")
    assert gaps
    assert gaps[0].missing == ("b",)


def test_gap_roundtrips_through_dict() -> None:
    engine = ReasoningEngine([Fact.of("a")], [Rule.of("r1", ("a", "b"), "目标")])
    restored = Gap.from_dict(engine.gaps("目标")[0].to_dict())
    assert restored is not None
    assert restored.missing == ("b",)
    assert Gap.from_dict({"goal": "", "missing": ["x"]}) is None
    assert Gap.from_dict({"goal": "目标", "missing": []}) is None
