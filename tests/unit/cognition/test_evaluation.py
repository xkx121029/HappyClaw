"""Evaluation: the three dimensions and report aggregation."""

from __future__ import annotations

from dataclasses import replace

from happyclaw.infra.cognition.calibration import CalibrationJournal
from happyclaw.infra.cognition.evaluation import (
    DEFAULT_CALIBRATION_CASES,
    DEFAULT_CAUSAL_CASES,
    DEFAULT_CONFLICT_CASES,
    DEFAULT_DERIVATION_CASES,
    DEFAULT_FUSION_CASES,
    DEFAULT_GENERALIZATION_CASES,
    DEFAULT_IMPROVEMENT_CASES,
    DEFAULT_PLAN_LESSON_CASES,
    DEFAULT_PROCEDURE_CASES,
    DEFAULT_PROMOTION_CASES,
    DEFAULT_PROOF_CASES,
    DEFAULT_QUESTION_CASES,
    DEFAULT_REASONING_CASES,
    DEFAULT_REINFORCEMENT_CASES,
    DEFAULT_REJECTION_CASES,
    DEFAULT_RESUME_CASES,
    DEFAULT_RETRIEVAL_CASES,
    DEFAULT_RULE_CASES,
    DEFAULT_SCHEMA_CASES,
    BenchmarkReport,
    BenchmarkSuite,
    CalibrationCase,
    DimensionScore,
    evaluate_calibration,
    evaluate_causal,
    evaluate_conflict,
    evaluate_derivation,
    evaluate_fusion,
    evaluate_generalization,
    evaluate_plan_lessons,
    evaluate_procedure,
    evaluate_promotion,
    evaluate_proof,
    evaluate_questions,
    evaluate_reasoning,
    evaluate_reinforcement,
    evaluate_rejection,
    evaluate_resume,
    evaluate_retrieval,
    evaluate_rule_learning,
    evaluate_schema,
    evaluate_self_improvement,
    save_report,
)
from happyclaw.infra.cognition.knowledge import KnowledgeLedger
from happyclaw.infra.cognition.memory import CognitiveMemory
from happyclaw.infra.cognition.plans import PlanStore
from happyclaw.infra.utils.paths import PathLayout


def test_reasoning_benchmark_uses_chains() -> None:
    score = evaluate_reasoning(DEFAULT_REASONING_CASES)
    assert score.dimension == "reasoning"
    assert score.total == len(DEFAULT_REASONING_CASES)
    assert score.passed == score.total
    assert score.score == 1.0
    detail = {item["id"]: item for item in score.details}
    assert detail["chain-weather"]["steps"] == ["r1", "r2"]


def test_reasoning_benchmark_covers_cross_modal_premises() -> None:
    case = next(item for item in DEFAULT_REASONING_CASES if item.id == "cross-modal-shared-entity")
    score = evaluate_reasoning((case,))
    assert score.passed == 1
    assert score.details[0]["steps"] == ["r1"]


def test_reasoning_benchmark_measures_contradictions() -> None:
    case = next(item for item in DEFAULT_REASONING_CASES if item.id == "contradiction")
    score = evaluate_reasoning((case,))
    assert score.passed == 1
    assert score.details[0]["contradictions"] == [["不需要 扩容", "需要 扩容"]]


def test_reasoning_benchmark_covers_cross_modal_conflicts() -> None:
    case = next(item for item in DEFAULT_REASONING_CASES if item.id == "cross-modal-conflict")
    score = evaluate_reasoning((case,))
    assert score.passed == 1
    assert score.details[0]["steps"] == ["r1"]


def test_reasoning_benchmark_covers_stale_conflicts() -> None:
    case = next(item for item in DEFAULT_REASONING_CASES if item.id == "cross-modal-stale")
    score = evaluate_reasoning((case,))
    assert score.passed == 1
    assert score.details[0]["steps"] == ["r1"]


def test_reasoning_benchmark_covers_cross_modal_trends() -> None:
    case = next(item for item in DEFAULT_REASONING_CASES if item.id == "cross-modal-trend")
    score = evaluate_reasoning((case,))
    assert score.passed == 1
    assert score.details[0]["steps"] == ["r1"]


def test_reasoning_benchmark_covers_mid_sentence_negation() -> None:
    case = next(
        item for item in DEFAULT_REASONING_CASES if item.id == "contradiction-mid-sentence"
    )
    score = evaluate_reasoning((case,))
    assert score.passed == 1
    assert score.details[0]["contradictions"] == [["写入 不会 失败", "写入 失败"]]


def test_reasoning_benchmark_measures_abduction() -> None:
    case = next(item for item in DEFAULT_REASONING_CASES if item.id == "abduction-missing-premise")
    score = evaluate_reasoning((case,))
    assert score.passed == 1
    assert score.details[0]["complete"] is False
    assert score.details[0]["missing"] == ["阈值 已超"]

    # A case that names the wrong missing premise must not pass.
    wrong = replace(case, expected_gaps=("不存在的 前提",))
    assert evaluate_reasoning((wrong,)).passed == 0


def test_generalization_benchmark_transfers_lessons(tmp_path) -> None:
    scratch = PathLayout(tmp_path / "home")
    score = evaluate_generalization(
        DEFAULT_GENERALIZATION_CASES,
        memory_factory=lambda: CognitiveMemory(scratch),
    )
    assert score.passed == score.total
    assert score.score == 1.0
    assert all(item["ratio"] == 1.0 for item in score.details)


def test_causal_benchmark_measures_necessity() -> None:
    score = evaluate_causal(DEFAULT_CAUSAL_CASES)
    assert score.dimension == "causal"
    assert score.total == len(DEFAULT_CAUSAL_CASES)
    assert score.passed == score.total
    detail = {item["id"]: item for item in score.details}
    assert detail["counterfactual-necessary"]["necessary"] is True
    assert detail["counterfactual-alternative"]["necessary"] is False
    assert detail["counterfactual-unrelated"]["reachable"] is False


def test_causal_benchmark_rejects_a_wrong_necessity_claim() -> None:
    case = next(item for item in DEFAULT_CAUSAL_CASES if item.id == "counterfactual-necessary")
    wrong = replace(case, expected_necessary=False)
    assert evaluate_causal((wrong,)).passed == 0


def test_procedure_benchmark_finds_a_finished_plan(tmp_path) -> None:
    scratch = PathLayout(tmp_path / "home")
    score = evaluate_procedure(
        DEFAULT_PROCEDURE_CASES, plan_factory=lambda: PlanStore(scratch)
    )
    assert score.dimension == "procedure"
    assert score.passed == score.total
    assert all(item["ok"] for item in score.details)


def test_procedure_benchmark_rejects_an_unrelated_probe(tmp_path) -> None:
    scratch = PathLayout(tmp_path / "home")
    case = replace(DEFAULT_PROCEDURE_CASES[0], probe="安排 下周 日程")
    assert evaluate_procedure((case,), plan_factory=lambda: PlanStore(scratch)).passed == 0


def test_self_improvement_benchmark_measures_batches(tmp_path) -> None:
    scratch = PathLayout(tmp_path / "home")
    score = evaluate_self_improvement(
        DEFAULT_IMPROVEMENT_CASES,
        ledger_factory=lambda: KnowledgeLedger(scratch),
    )
    assert score.total == len(DEFAULT_IMPROVEMENT_CASES)
    assert score.passed == score.total
    assert 0.0 < score.score <= 1.0
    used = {item["id"]: item["batches_used"] for item in score.details}
    assert used["approval-pattern"] == 1
    assert used["deploy-pattern"] == 2


def test_promotion_benchmark_measures_episodes(tmp_path) -> None:
    scratch = PathLayout(tmp_path / "home")
    score = evaluate_promotion(
        DEFAULT_PROMOTION_CASES,
        memory_factory=lambda: CognitiveMemory(scratch),
        ledger_factory=lambda: KnowledgeLedger(scratch),
    )
    assert score.dimension == "promotion"
    assert score.passed == score.total
    # Both cases acquire at the minimum support, so efficiency is full.
    assert score.score == 1.0
    used = {item["id"]: item["episodes_used"] for item in score.details}
    assert used["deploy-lesson"] == 2
    assert used["docs-lesson"] == 2


def test_promotion_benchmark_rejects_an_unretrievable_lesson(tmp_path) -> None:
    scratch = PathLayout(tmp_path / "home")
    case = replace(DEFAULT_PROMOTION_CASES[0], expected="不存在的经验")
    score = evaluate_promotion(
        (case,),
        memory_factory=lambda: CognitiveMemory(scratch),
        ledger_factory=lambda: KnowledgeLedger(scratch),
    )
    assert score.passed == 0
    assert score.score == 0.0


def test_reasoning_benchmark_checks_justification() -> None:
    score = evaluate_reasoning(DEFAULT_REASONING_CASES)
    detail = {item["id"]: item for item in score.details}
    assert detail["justification-necessary"]["necessary"] == ["服务器 内存 高", "阈值 已超"]
    assert detail["justification-redundant"]["necessary"] == []
    assert detail["justification-mixed"]["necessary"] == ["磁盘 满"]
    assert detail["justification-mixed"]["redundant"] == ["磁盘 告警"]


def test_reasoning_benchmark_rejects_a_wrong_justification() -> None:
    case = replace(
        next(item for item in DEFAULT_REASONING_CASES if item.id == "justification-mixed"),
        expected_necessary=("磁盘 告警",),
    )
    score = evaluate_reasoning((case,))
    assert score.passed == 0


def test_resume_benchmark_continues_an_open_plan(tmp_path) -> None:
    scratch = PathLayout(tmp_path / "home")
    score = evaluate_resume(
        DEFAULT_RESUME_CASES, plan_factory=lambda: PlanStore(scratch)
    )
    assert score.dimension == "resume"
    assert score.passed == score.total
    detail = {item["id"]: item for item in score.details}
    assert detail["resume-partial"]["remaining"] == ["execute", "record"]
    assert detail["resume-partial"]["done"] == ["ground", "recall"]
    assert detail["resume-complete-is-not-resumed"]["remaining"] == []


def test_resume_benchmark_rejects_a_rebuilt_plan(tmp_path) -> None:
    scratch = PathLayout(tmp_path / "home")
    # Claiming all four steps remain must fail: two already ran.
    case = replace(
        DEFAULT_RESUME_CASES[0],
        expected_remaining=("ground", "recall", "execute", "record"),
    )
    score = evaluate_resume((case,), plan_factory=lambda: PlanStore(scratch))
    assert score.passed == 0


def test_schema_benchmark_aggregates_a_family() -> None:
    score = evaluate_schema(DEFAULT_SCHEMA_CASES)
    assert score.dimension == "schema"
    assert score.passed == score.total
    detail = {item["id"]: item for item in score.details}
    assert detail["deploy-schema"]["samples"] == 6
    assert detail["deploy-schema"]["success_rate"] == 0.6667
    # A single episode is not a pattern, so no schema is invented.
    assert detail["singleton-stays-an-episode"]["schemas"] == 0


def test_schema_benchmark_rejects_an_unconsolidated_family() -> None:
    # Claiming the family has three samples must fail: the schema aggregates six.
    case = replace(DEFAULT_SCHEMA_CASES[0], expected_samples=3)
    score = evaluate_schema((case,))
    assert score.passed == 0


def test_calibration_benchmark_measures_honesty(tmp_path) -> None:
    scratch = PathLayout(tmp_path / "home")
    score = evaluate_calibration(
        DEFAULT_CALIBRATION_CASES,
        journal_factory=lambda: CalibrationJournal(scratch),
    )
    assert score.dimension == "calibration"
    assert score.passed == score.total
    assert score.score == 1.0
    detail = {item["id"]: item for item in score.details}
    assert detail["overconfident-shrinks"]["factor"] == 0.5
    assert detail["calibrated-holds"]["factor"] == 1.0
    assert detail["too-few-samples"]["samples"] == 2


def test_calibration_benchmark_rejects_a_journal_that_never_shrinks(tmp_path) -> None:
    scratch = PathLayout(tmp_path / "home")
    # Claiming the factor stays 1.0 after four failures must fail the case.
    case = replace(DEFAULT_CALIBRATION_CASES[0], expected_factor=1.0)
    score = evaluate_calibration(
        (case,), journal_factory=lambda: CalibrationJournal(scratch)
    )
    assert score.passed == 0
    assert score.score == 0.0


def test_calibration_benchmark_rejects_a_wrong_bias_direction(tmp_path) -> None:
    scratch = PathLayout(tmp_path / "home")
    case = CalibrationCase(
        id="wrong-bias", turns=((0.9, False),) * 4, expected_bias="calibrated"
    )
    score = evaluate_calibration(
        (case,), journal_factory=lambda: CalibrationJournal(scratch)
    )
    assert score.passed == 0


def test_proof_benchmark_replays_stored_chains() -> None:
    score = evaluate_proof(DEFAULT_PROOF_CASES)
    assert score.dimension == "proof"
    assert score.passed == score.total
    detail = {item["id"]: item for item in score.details}
    assert detail["proof-reproduces-the-conclusion"]["holds"] is True
    assert detail["changed-rule-invalidates-the-proof"]["retired"] is True
    assert detail["missing-rule-invalidates-the-proof"]["holds"] is False


def test_proof_benchmark_rejects_a_stale_chain_that_still_holds() -> None:
    # Claiming an invalidated chain still holds must fail.
    case = replace(DEFAULT_PROOF_CASES[1], expected_holds=True)
    score = evaluate_proof((case,))
    assert score.passed == 0


def test_question_benchmark_closes_gaps_that_knowledge_covers() -> None:
    score = evaluate_questions(DEFAULT_QUESTION_CASES)
    assert score.dimension == "questions"
    assert score.total == len(DEFAULT_QUESTION_CASES)
    assert score.passed == score.total
    detail = {item["id"]: item for item in score.details}
    assert detail["gap-becomes-an-open-question"]["open"] == 1
    assert detail["learning-closes-the-question"]["resolved"] == 1
    assert detail["learning-closes-the-question"]["derived"] is True
    assert detail["unrelated-knowledge-keeps-the-question-open"]["open"] == 1


def test_question_benchmark_rejects_learning_that_does_not_answer() -> None:
    # Claiming unrelated documents closed the gap must fail.
    case = replace(DEFAULT_QUESTION_CASES[2], expected_resolved=1)
    score = evaluate_questions((case,))
    assert score.passed == 0


def test_rule_benchmark_learns_repeated_statements() -> None:
    score = evaluate_rule_learning(DEFAULT_RULE_CASES)
    assert score.dimension == "rules"
    assert score.total == len(DEFAULT_RULE_CASES)
    assert score.passed == score.total
    detail = {item["id"]: item for item in score.details}
    assert detail["repeated-rule-becomes-usable"]["rules"] == [(("磁盘 满",), "写入 失败")]
    assert detail["single-mention-is-not-a-rule"]["rules"] == []
    assert detail["learned-rule-is-opt-in"]["complete"] is False
    assert detail["conjunction-rule-needs-both-premises"]["complete"] is False
    assert detail["conjunction-rule-fires-with-both-premises"]["complete"] is True
    assert detail["disjunction-rule-fires-with-either-premise"]["complete"] is True
    assert detail["disjunction-rule-needs-at-least-one-premise"]["complete"] is False


def test_rule_benchmark_rejects_learning_without_support() -> None:
    # Claiming a single mention is already a rule must fail.
    case = replace(DEFAULT_RULE_CASES[1], expected_rules=((("磁盘 满",), "写入 失败"),))
    score = evaluate_rule_learning((case,))
    assert score.passed == 0


def test_rejection_benchmark_makes_the_verdict_stick() -> None:
    score = evaluate_rejection(DEFAULT_REJECTION_CASES)
    assert score.dimension == "rejection"
    assert score.passed == score.total
    detail = {item["id"]: item for item in score.details}
    assert detail["rejected-statement-returns-weaker"]["confidence"] == 0.3
    assert detail["stronger-evidence-lifts-the-penalty"]["confidence"] == 0.6
    assert detail["unrelated-statement-is-not-penalised"]["confidence"] == 0.8


def test_rejection_benchmark_rejects_a_full_strength_return() -> None:
    # Claiming the loser returns at full strength must fail.
    case = replace(DEFAULT_REJECTION_CASES[0], expected_confidence=0.6)
    score = evaluate_rejection((case,))
    assert score.passed == 0


def test_conflict_benchmark_arbitrates_by_evidence() -> None:
    score = evaluate_conflict(DEFAULT_CONFLICT_CASES)
    assert score.dimension == "conflict"
    assert score.passed == score.total
    detail = {item["id"]: item for item in score.details}
    assert detail["conflict-arbitrated-by-confidence"]["winner"] == "需要 扩容"
    assert detail["conflict-arbitrated-by-support"]["winner"] == "不需要 扩容"
    assert detail["no-false-conflict"]["conflicts"] == 0
    assert detail["conflict-mid-sentence-negation"]["winner"] == "服务 启动"


def test_conflict_benchmark_rejects_a_wrong_winner() -> None:
    # Claiming the weaker atom wins must fail.
    case = replace(DEFAULT_CONFLICT_CASES[0], expected_winner="不需要 扩容")
    score = evaluate_conflict((case,))
    assert score.passed == 0


def test_derivation_benchmark_closes_the_loop() -> None:
    score = evaluate_derivation(DEFAULT_DERIVATION_CASES)
    assert score.dimension == "derivation"
    assert score.passed == score.total
    detail = {item["id"]: item for item in score.details}
    assert detail["derived-closes-the-loop"]["stored"] is True
    assert detail["derived-closes-the-loop"]["derived"] == ["磁盘 异常"]
    assert detail["derived-is-not-a-premise-by-default"]["complete"] is False
    assert detail["low-confidence-is-not-remembered"]["stored"] is False


def test_derivation_benchmark_rejects_a_missing_loop() -> None:
    # Claiming the default turn reaches the goal must fail: the atom is inferred.
    case = replace(DEFAULT_DERIVATION_CASES[1], expected_complete=True)
    score = evaluate_derivation((case,))
    assert score.passed == 0


def test_fusion_benchmark_learns_which_modality_arrives_late() -> None:
    score = evaluate_fusion(DEFAULT_FUSION_CASES)
    assert score.dimension == "fusion"
    assert score.passed == score.total
    detail = {item["id"]: item for item in score.details}
    assert detail["stale-image-loses-trust"]["factors"]["image"] == 0.9
    assert "text" not in detail["stale-image-loses-trust"]["factors"]
    assert detail["repeated-stale-losses-hit-the-floor"]["factors"]["image"] == 0.5
    assert round(detail["fresh-wins-restore-trust"]["factors"]["image"], 4) == 0.8439


def test_fusion_benchmark_rejects_a_wrong_recovery_factor() -> None:
    case = next(item for item in DEFAULT_FUSION_CASES if item.id == "fresh-wins-restore-trust")
    wrong = replace(case, expected_factor=0.9)
    assert evaluate_fusion((wrong,)).passed == 0


def test_fusion_benchmark_rejects_penalising_the_winner() -> None:
    # Claiming the newer reading was penalised too must fail.
    case = replace(DEFAULT_FUSION_CASES[0], expected_untouched="image")
    score = evaluate_fusion((case,))
    assert score.passed == 0


def test_reinforcement_benchmark_rewards_successful_reuse() -> None:
    score = evaluate_reinforcement(DEFAULT_REINFORCEMENT_CASES)
    assert score.dimension == "reinforcement"
    assert score.passed == score.total
    detail = {item["id"]: item for item in score.details}
    assert detail["reinforced-episode-wins-the-tie"]["order"][0] == 0
    assert detail["reinforcement-persists"]["order"][0] == 0


def test_reinforcement_benchmark_rejects_the_wrong_winner() -> None:
    case = replace(DEFAULT_REINFORCEMENT_CASES[0], expected_first=1)
    score = evaluate_reinforcement((case,))
    assert score.passed == 0


def test_retrieval_benchmark_prefers_fresh_evidence() -> None:
    score = evaluate_retrieval(DEFAULT_RETRIEVAL_CASES)
    assert score.dimension == "retrieval"
    assert score.passed == score.total
    detail = {item["id"]: item for item in score.details}
    assert detail["fresher-atom-wins-the-tie"]["order"][0] == "排查 部署 失败"
    assert detail["confidence-still-dominates"]["order"][0] == "部署 失败 排查"


def test_retrieval_benchmark_rejects_a_stale_winner() -> None:
    case = replace(DEFAULT_RETRIEVAL_CASES[0], expected_first="部署 失败 排查")
    assert evaluate_retrieval((case,)).passed == 0


def test_plan_lesson_benchmark_learns_from_failures() -> None:
    score = evaluate_plan_lessons(DEFAULT_PLAN_LESSON_CASES)
    assert score.dimension == "plan-lessons"
    assert score.passed == score.total
    detail = {item["id"]: item for item in score.details}
    assert detail["failed-plan-becomes-a-warning"]["success"] is False
    assert detail["failed-plan-becomes-a-warning"]["episodes"] == 1
    assert detail["completed-plan-becomes-a-success"]["success"] is True


def test_plan_lesson_benchmark_rejects_a_missing_warning() -> None:
    case = replace(DEFAULT_PLAN_LESSON_CASES[0], expected_lesson="不存在的 经验")
    assert evaluate_plan_lessons((case,)).passed == 0


def test_suite_aggregates_and_saves(tmp_path) -> None:
    scratch = PathLayout(tmp_path / "home")
    report = BenchmarkSuite().run(
        memory_factory=lambda: CognitiveMemory(scratch),
        ledger_factory=lambda: KnowledgeLedger(scratch),
        plan_factory=lambda: PlanStore(scratch),
        calibration_factory=lambda: CalibrationJournal(scratch),
    )
    assert 0.9 <= report.overall <= 1.0
    # 0.75 from document batches; promotion, calibration, derivation, conflict
    # arbitration, rejection feedback, proof replay, question closure and rule
    # induction all score 1.0.
    assert abs(report.improvement.score - 32.5 / 33) < 1e-9
    # Both sub-suites are folded into their dimension.
    assert report.reasoning.total == (
        len(DEFAULT_REASONING_CASES)
        + len(DEFAULT_FUSION_CASES)
        + len(DEFAULT_CAUSAL_CASES)
    )
    assert report.generalization.total == (
        len(DEFAULT_GENERALIZATION_CASES)
        + len(DEFAULT_PROCEDURE_CASES)
        + len(DEFAULT_RESUME_CASES)
        + len(DEFAULT_SCHEMA_CASES)
        + len(DEFAULT_REINFORCEMENT_CASES)
        + len(DEFAULT_PLAN_LESSON_CASES)
    )
    assert report.improvement.total == (
        len(DEFAULT_IMPROVEMENT_CASES)
        + len(DEFAULT_PROMOTION_CASES)
        + len(DEFAULT_CALIBRATION_CASES)
        + len(DEFAULT_DERIVATION_CASES)
        + len(DEFAULT_CONFLICT_CASES)
        + len(DEFAULT_REJECTION_CASES)
        + len(DEFAULT_PROOF_CASES)
        + len(DEFAULT_QUESTION_CASES)
        + len(DEFAULT_RULE_CASES)
        + len(DEFAULT_RETRIEVAL_CASES)
    )
    suites = {item["suite"] for item in report.reasoning.details}
    assert suites == {"reasoning", "fusion", "causal"}
    payload = report.to_dict()
    assert set(payload) == {"overall", "reasoning", "generalization", "improvement", "created_at"}

    name = save_report(scratch, report)
    assert (scratch.root / "cognition" / "benchmarks" / name).is_file()


def _report(
    reasoning: float,
    generalization: float,
    improvement: float,
    *,
    created_at: int,
) -> BenchmarkReport:
    return BenchmarkReport(
        reasoning=DimensionScore("reasoning", reasoning, 8, 8),
        generalization=DimensionScore("generalization", generalization, 3, 3),
        improvement=DimensionScore("improvement", improvement, 1, 2),
        overall=0.4 * reasoning + 0.3 * generalization + 0.3 * improvement,
        created_at=created_at,
    )


def test_compare_flags_a_dimension_regression() -> None:
    previous = _report(1.0, 1.0, 0.75, created_at=100)
    current = _report(0.5, 1.0, 0.75, created_at=200)

    trend = current.compare(previous)
    assert trend.regressed is True
    assert trend.regressions == ("reasoning",)
    assert abs(trend.overall_delta + 0.2) < 1e-9
    deltas = {item.dimension: item for item in trend.dimensions}
    assert deltas["reasoning"].delta == -0.5
    assert deltas["reasoning"].regressed is True
    assert deltas["generalization"].regressed is False
    assert trend.to_dict()["regressions"] == ["reasoning"]


def test_compare_ignores_small_drops() -> None:
    previous = _report(1.0, 1.0, 0.75, created_at=100)
    current = _report(0.96, 1.0, 0.75, created_at=200)

    trend = current.compare(previous)
    assert trend.regressed is False
    assert trend.regressions == ()


def test_report_roundtrips_through_dict() -> None:
    report = _report(1.0, 0.5, 0.75, created_at=123)
    assert BenchmarkReport.from_dict(report.to_dict()) == report


def test_save_report_keeps_same_second_runs(tmp_path) -> None:
    scratch = PathLayout(tmp_path / "home")
    first = save_report(scratch, _report(1.0, 1.0, 0.75, created_at=100))
    second = save_report(scratch, _report(0.5, 1.0, 0.75, created_at=100))
    assert first != second
    assert (scratch.root / "cognition" / "benchmarks" / second).is_file()
