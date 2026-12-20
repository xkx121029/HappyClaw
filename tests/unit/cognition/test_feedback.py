"""Lesson feedback: transferred lessons are ranked by their track record."""

from __future__ import annotations

import json

from happyclaw.infra.cognition.autolearn import AutoLearner
from happyclaw.infra.cognition.feedback import LessonFeedback
from happyclaw.infra.cognition.service import CognitionService
from happyclaw.infra.db.repos.thread_messages import ThreadMessageInput
from happyclaw.infra.utils.paths import PathLayout


def _feedback(tmp_path) -> LessonFeedback:
    return LessonFeedback(PathLayout(tmp_path / "home"), clock=lambda: 1000)


def _item(role: str, text: str) -> ThreadMessageInput:
    return ThreadMessageInput(
        message_id=None,
        role=role,
        message_json=json.dumps(
            {"type": role, "data": {"content": text, "additional_kwargs": {}}},
            ensure_ascii=False,
        ),
        created_at=1000,
    )


def test_new_lesson_starts_neutral(tmp_path) -> None:
    feedback = _feedback(tmp_path)
    assert feedback.reliability("从未用过") == 0.5
    assert feedback.stats() == {}


def test_record_credits_and_blames(tmp_path) -> None:
    feedback = _feedback(tmp_path)
    feedback.record(["先检查端口占用"], success=True)
    feedback.record(["先检查端口占用"], success=False)
    stat = feedback.stats()["先检查端口占用"]
    assert (stat.applied, stat.succeeded, stat.failed) == (2, 1, 1)
    assert stat.reliability == 0.5
    assert stat.last_applied == 1000


def test_record_deduplicates_within_one_turn(tmp_path) -> None:
    feedback = _feedback(tmp_path)
    feedback.record(["同一条", "同一条"], success=True)
    assert feedback.stats()["同一条"].applied == 1


def test_rank_puts_reliable_lessons_first_and_keeps_unknown_order(tmp_path) -> None:
    feedback = _feedback(tmp_path)
    for _ in range(2):
        feedback.record(["总是失败"], success=False)
    for _ in range(3):
        feedback.record(["总是成功"], success=True)

    ranked = feedback.rank(["总是失败", "未知甲", "总是成功", "未知乙"])
    assert ranked[0] == "总是成功"
    assert ranked[-1] == "总是失败"
    # Unknown lessons keep their relative order.
    assert ranked.index("未知甲") < ranked.index("未知乙")


def test_rank_drops_retired_lessons(tmp_path) -> None:
    feedback = _feedback(tmp_path)
    for _ in range(3):
        feedback.record(["总是失败"], success=False)
    assert feedback.retired() == ("总是失败",)
    assert feedback.rank(["总是失败", "未知"]) == ["未知"]


def test_retirement_needs_enough_evidence(tmp_path) -> None:
    feedback = _feedback(tmp_path)
    feedback.record(["只失败一次"], success=False)
    feedback.record(["只失败两次"], success=False)
    feedback.record(["只失败两次"], success=False)
    assert feedback.retired() == ()
    assert feedback.stats()["只失败两次"].retired is False


def test_retired_lesson_can_recover(tmp_path) -> None:
    feedback = _feedback(tmp_path)
    for _ in range(3):
        feedback.record(["时好时坏"], success=False)
    assert feedback.stats()["时好时坏"].retired is True
    for _ in range(4):
        feedback.record(["时好时坏"], success=True)
    # 4 successes out of 7 → 5/9 ≈ 0.56, back above the threshold.
    assert feedback.stats()["时好时坏"].retired is False
    assert feedback.rank(["时好时坏"]) == ["时好时坏"]


def test_summary_flags_retired_lessons(tmp_path) -> None:
    feedback = _feedback(tmp_path)
    for _ in range(3):
        feedback.record(["总是失败"], success=False)
    feedback.record(["总是成功"], success=True)
    summary = {item["lesson"]: item for item in feedback.summary(limit=5)}
    assert summary["总是失败"]["retired"] is True
    assert summary["总是成功"]["retired"] is False


def test_summary_is_sorted_by_usage(tmp_path) -> None:
    feedback = _feedback(tmp_path)
    feedback.record(["少用"], success=True)
    for _ in range(3):
        feedback.record(["常用"], success=True)
    summary = feedback.summary(limit=5)
    assert [item["lesson"] for item in summary] == ["常用", "少用"]
    # Laplace smoothing: 3/3 successes is 0.8, never a certainty.
    assert summary[0]["reliability"] == 0.8


def test_corrupt_store_is_ignored(tmp_path) -> None:
    feedback = _feedback(tmp_path)
    path = tmp_path / "home" / "cognition" / "feedback" / "lessons.json"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("[]", encoding="utf-8")
    assert feedback.stats() == {}
    feedback.record(["新经验"], success=True)
    assert feedback.stats()["新经验"].applied == 1


def test_autolearn_records_feedback_for_prior_lessons(tmp_path) -> None:
    paths = PathLayout(tmp_path / "home")
    learner = AutoLearner(paths, min_chars=0, batch_size=99, clock=lambda: 1000)

    # A failed turn writes a lesson; the next similar turn is credited against it.
    learner.observe(
        [_item("human", "部署 服务 失败 排查 端口 占用"), _item("ai", "连接被拒绝")],
        failed=True,
    )
    assert LessonFeedback(paths).stats() == {}

    learner.observe(
        [_item("human", "部署 服务 失败 排查 端口 占用 情况"), _item("ai", "换端口后成功")],
    )
    stats = LessonFeedback(paths).stats()
    assert stats
    lesson = next(iter(stats))
    assert stats[lesson].applied == 1
    assert stats[lesson].succeeded == 1


def test_service_transfer_ranks_by_feedback(tmp_path) -> None:
    service = CognitionService(PathLayout(tmp_path / "home"))
    service.remember(
        task="部署 服务 失败 排查",
        outcome="端口被占用",
        lessons=("先检查端口占用", "再回滚发布"),
    )
    service.feedback.record(["先检查端口占用"], success=False)
    service.feedback.record(["先检查端口占用"], success=False)

    plan = service.transfer("部署 新服务 失败")
    assert plan.lessons[0] == "再回滚发布"
    assert plan.lessons[-1] == "先检查端口占用"


def test_service_transfer_drops_retired_lessons(tmp_path) -> None:
    service = CognitionService(PathLayout(tmp_path / "home"))
    service.remember(
        task="部署 服务 失败 排查",
        outcome="端口被占用",
        lessons=("先检查端口占用", "再回滚发布"),
    )
    for _ in range(3):
        service.feedback.record(["先检查端口占用"], success=False)

    plan = service.transfer("部署 新服务 失败")
    assert plan.lessons == ("再回滚发布",)


def test_status_exposes_feedback(tmp_path) -> None:
    service = CognitionService(PathLayout(tmp_path / "home"))
    service.feedback.record(["先检查端口占用"], success=True)
    status = service.status()
    assert status["feedback"][0]["lesson"] == "先检查端口占用"
    assert status["retired_lessons"] == 0


def test_status_counts_retired_lessons(tmp_path) -> None:
    service = CognitionService(PathLayout(tmp_path / "home"))
    for _ in range(3):
        service.feedback.record(["总是失败"], success=False)
    assert service.status()["retired_lessons"] == 1
