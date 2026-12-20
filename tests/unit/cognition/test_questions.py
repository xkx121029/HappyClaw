"""Open questions: a recorded gap is closed when knowledge covers it."""

from __future__ import annotations

from happyclaw.infra.cognition.questions import MAX_QUESTIONS, OpenQuestion, QuestionBook
from happyclaw.infra.cognition.reasoning import Rule
from happyclaw.infra.utils.paths import PathLayout


def _book(tmp_path) -> QuestionBook:
    return QuestionBook(PathLayout(tmp_path / "home"), clock=lambda: 1000)


def _capacity_rule() -> Rule:
    return Rule.of("r1", ("现有 数据", "集群 余量"), "需要 扩容", 0.9)


def test_gap_is_recorded_and_repeat_asks_are_counted(tmp_path) -> None:
    book = _book(tmp_path)
    first = book.record("需要 扩容", ["集群 余量"])
    again = book.record("需要 扩容", ["集群 余量"])

    assert first is not None and again is not None
    # The same gap is one entry with evidence that it persists, not two entries.
    assert again.id == first.id
    assert again.asked == 2
    assert len(book.open()) == 1
    assert book.stats()["open"] == 1


def test_record_ignores_empty_input(tmp_path) -> None:
    book = _book(tmp_path)
    assert book.record("", ["集群 余量"]) is None
    assert book.record("需要 扩容", []) is None
    assert book.stats()["total"] == 0


def test_new_knowledge_closes_the_question(tmp_path) -> None:
    book = _book(tmp_path)
    question = book.record("需要 扩容", ["集群 余量"])
    assert question is not None

    resolved = book.resolve(
        [("「集群 余量」在多篇材料中共同出现", "atom-1")]
    )

    assert [item.id for item in resolved] == [question.id]
    assert book.open() == []
    closed = book.resolved()[0]
    assert closed.status == "resolved"
    assert closed.resolved_by == ("atom-1",)
    assert "补齐" in closed.explain()


def test_closing_the_gap_reproduces_the_goal(tmp_path) -> None:
    book = _book(tmp_path)
    book.record(
        "需要 扩容",
        ["集群 余量"],
        known=("现有 数据",),
        rules=(_capacity_rule(),),
    )

    resolved = book.resolve([("集群 余量 不足", "atom-1")])

    assert resolved[0].reproduced is True
    assert resolved[0].confidence == 0.9
    assert [step["rule_id"] for step in resolved[0].steps] == ["r1"]
    assert "重新推出" in resolved[0].explain()


def test_closing_the_gap_can_still_leave_the_goal_underivable(tmp_path) -> None:
    book = _book(tmp_path)
    # The stored rule needs a premise the gap did not name, so filling the gap
    # is not the same thing as deriving the goal.
    book.record(
        "需要 扩容",
        ["集群 余量"],
        known=("现有 数据",),
        rules=(Rule.of("r1", ("集群 余量", "预算 通过"), "需要 扩容", 0.9),),
    )

    resolved = book.resolve([("集群 余量 不足", "atom-1")])

    assert resolved[0].reproduced is False
    assert resolved[0].confidence == 0.0
    assert "仍无法复现" in resolved[0].explain()


def test_repeat_ask_keeps_the_newest_rules(tmp_path) -> None:
    book = _book(tmp_path)
    first = book.record("需要 扩容", ["集群 余量"], rules=(_capacity_rule(),))
    edited = Rule.of("r1", ("现有 数据", "集群 余量"), "需要 扩容", 0.6)
    second = book.record("需要 扩容", ["集群 余量"], rules=(edited,))

    assert first is not None and second is not None
    assert second.asked == 2
    assert second.rules == (("r1", ("现有 数据", "集群 余量"), "需要 扩容", 0.6),)


def test_unrelated_statement_keeps_the_question_open(tmp_path) -> None:
    book = _book(tmp_path)
    book.record("需要 扩容", ["集群 余量"])

    assert book.resolve([("「文档 版本」在多篇材料中共同出现", "atom-2")]) == []
    assert len(book.open()) == 1
    assert book.resolved() == []


def test_every_missing_premise_must_be_covered(tmp_path) -> None:
    book = _book(tmp_path)
    book.record("需要 扩容", ["集群 余量", "预算 通过"])

    assert book.resolve([("集群 余量 不足", "atom-1")]) == []
    resolved = book.resolve([("集群 余量 不足", "atom-1"), ("预算 通过", "atom-2")])
    assert len(resolved) == 1
    assert resolved[0].resolved_by == ("atom-1", "atom-2")


def test_resolved_gap_can_be_asked_again(tmp_path) -> None:
    book = _book(tmp_path)
    first = book.record("需要 扩容", ["集群 余量"])
    assert first is not None
    book.resolve([("集群 余量 不足", "atom-1")])

    # A new turn that still cannot derive the goal is a new gap, not a repeat.
    second = book.record("需要 扩容", ["集群 余量"])
    assert second is not None
    assert second.id != first.id
    assert second.asked == 1
    assert len(book.open()) == 1
    assert len(book.resolved()) == 1


def test_questions_survive_a_new_book(tmp_path) -> None:
    paths = PathLayout(tmp_path / "home")
    book = QuestionBook(paths, clock=lambda: 1000)
    book.record("需要 扩容", ["集群 余量"])

    reopened = QuestionBook(paths, clock=lambda: 2000)
    open_items = reopened.open()
    assert len(open_items) == 1
    assert open_items[0].missing == ("集群 余量",)
    assert open_items[0].created_at == 1000


def test_resolved_questions_are_pruned_first(tmp_path) -> None:
    book = _book(tmp_path)
    for index in range(MAX_QUESTIONS + 5):
        book.record(f"目标 {index}", [f"前提 {index}"])
        book.resolve([(f"前提 {index}", f"atom-{index}")])

    kept = book.list_questions(limit=10_000)
    assert len(kept) <= MAX_QUESTIONS
    # The newest gaps survive; history is what gets trimmed.
    assert any(item.goal == f"目标 {MAX_QUESTIONS + 4}" for item in kept)


def test_open_question_roundtrip() -> None:
    question = OpenQuestion(
        id="q1",
        goal="需要 扩容",
        missing=("集群 余量",),
        known=("现有 数据",),
        rules=(("r1", ("现有 数据", "集群 余量"), "需要 扩容", 0.9),),
        status="resolved",
        resolved_by=("atom-1",),
        reproduced=True,
        confidence=0.9,
        steps=(
            {
                "rule_id": "r1",
                "premises": ["现有 数据", "集群 余量"],
                "conclusion": "需要 扩容",
                "confidence": 0.9,
                "explanation": "",
            },
        ),
    )
    restored = OpenQuestion.from_dict(question.to_dict())
    assert restored == question
    assert OpenQuestion.from_dict({"goal": "", "missing": []}) is None
