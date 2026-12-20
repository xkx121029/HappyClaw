"""Autonomous learning: finished turns become episodes and batched knowledge."""

from __future__ import annotations

import json

from happyclaw.infra.cognition.autolearn import (
    AutoLearner,
    autolearn_enabled,
    digest_turn,
)
from happyclaw.infra.cognition.knowledge import KnowledgeLedger
from happyclaw.infra.cognition.memory import CognitiveMemory
from happyclaw.infra.cognition.reasoning import Rule
from happyclaw.infra.cognition.service import CognitionService
from happyclaw.infra.db.repos.thread_messages import ThreadMessageInput
from happyclaw.infra.gateway.process.message_keys import STREAM_ERROR_FLAG
from happyclaw.infra.utils.paths import PathLayout


def _item(role: str, content: object, *, extra: dict | None = None, tools: list | None = None):
    data: dict = {"content": content, "additional_kwargs": extra or {}}
    if tools is not None:
        data["tool_calls"] = tools
    return ThreadMessageInput(
        message_id=None,
        role=role,
        message_json=json.dumps({"type": role, "data": data}, ensure_ascii=False),
        created_at=1000,
    )


def _learner(tmp_path, *, batch_size: int = 5, min_chars: int = 0) -> AutoLearner:
    paths = PathLayout(tmp_path / "home")
    return AutoLearner(
        paths,
        memory=CognitiveMemory(paths, clock=lambda: 1000),
        ledger=KnowledgeLedger(paths, clock=lambda: 1000),
        batch_size=batch_size,
        min_chars=min_chars,
        clock=lambda: 1000,
    )


def test_observe_consolidates_every_n_turns(tmp_path) -> None:
    paths = PathLayout(tmp_path / "home")
    memory = CognitiveMemory(paths, clock=lambda: 1000)
    learner = AutoLearner(
        paths,
        memory=memory,
        ledger=KnowledgeLedger(paths, clock=lambda: 1000),
        batch_size=99,
        min_chars=0,
        consolidate_every=2,
        clock=lambda: 1000,
    )
    items = [
        _item("human", "部署 服务 失败 排查"),
        _item("ai", "端口被占用，先换端口再重试"),
    ]
    learner.observe(items)
    assert memory.stats()["schemas"] == 0
    learner.observe(items)
    # Two finished turns of the same task become one schema.
    assert memory.stats()["schemas"] == 1


def test_observe_resolves_the_stated_confidence(tmp_path) -> None:
    paths = PathLayout(tmp_path / "home")
    service = CognitionService(paths, clock=lambda: 1000)
    service.think(
        "部署 服务 失败 排查",
        facts=("部署 失败",),
        rules=(Rule.of("r1", ("部署 失败",), "需要 回滚"),),
        goal="需要 回滚",
    )
    assert service.calibration.stats()["samples"] == 0

    learner = AutoLearner(
        paths,
        memory=service.memory,
        ledger=service.ledger,
        calibration=service.calibration,
        batch_size=5,
        min_chars=0,
        clock=lambda: 1000,
    )
    learner.observe(
        [
            _item("human", "部署 服务 失败 排查"),
            _item("ai", "端口被占用，先换端口再重试"),
        ]
    )
    # The finished turn judges the confidence the layer stated for its task.
    assert service.calibration.stats()["samples"] == 1


def test_digest_extracts_task_outcome_and_tools() -> None:
    items = [
        _item("human", "部署 服务 失败 排查"),
        _item("ai", "", tools=[{"name": "shell", "args": {}}]),
        _item("ai", "端口被占用，先换端口再重试"),
    ]
    digest = digest_turn(items)
    assert digest is not None
    assert digest.task == "部署 服务 失败 排查"
    assert digest.outcome == "端口被占用，先换端口再重试"
    assert digest.success is True
    assert digest.tools == ("shell",)
    assert "该任务需要工具：shell" in digest.lessons()


def test_digest_reads_content_blocks_and_error_flag() -> None:
    items = [
        _item("human", [{"type": "text", "text": "整理 本周 日程"}]),
        _item("ai", "模型超时", extra={STREAM_ERROR_FLAG: True}),
    ]
    digest = digest_turn(items)
    assert digest is not None
    assert digest.task == "整理 本周 日程"
    assert digest.success is False
    assert digest.error == "模型超时"
    assert any("先排查" in lesson for lesson in digest.lessons())


def test_digest_requires_user_text() -> None:
    assert digest_turn([_item("ai", "只有回复")]) is None


def test_digest_uses_the_last_user_message() -> None:
    # Resumed turns can carry earlier history; the newest request is the task.
    items = [
        _item("human", "旧 任务 描述"),
        _item("ai", "旧 回复"),
        _item("human", "新 任务 描述"),
        _item("ai", "新 回复"),
    ]
    digest = digest_turn(items)
    assert digest is not None
    assert digest.task == "新 任务 描述"
    assert digest.outcome == "新 回复"


def test_observe_records_episode_and_buffers_documents(tmp_path) -> None:
    learner = _learner(tmp_path, batch_size=5)
    result = learner.observe(
        [_item("human", "部署 服务 失败 排查"), _item("ai", "端口被占用")],
        agent_id="a1",
    )
    assert result is not None
    assert result.success is True
    assert result.delta is None
    assert result.buffered == 2
    assert learner.pending() == 2

    episodes = CognitiveMemory(PathLayout(tmp_path / "home")).list_episodes()
    assert [item.id for item in episodes] == [result.episode_id]
    assert episodes[0].agent_id == "a1"
    assert episodes[0].tags == ("auto",)


def test_repeated_turn_lessons_become_knowledge(tmp_path) -> None:
    learner = _learner(tmp_path, batch_size=5)
    items = [
        _item("human", "部署 服务 失败 排查"),
        _item("ai", "", tools=[{"name": "shell", "args": {}}]),
        _item("ai", "端口被占用"),
    ]
    learner.observe(items)
    learner.observe(items)

    atoms = KnowledgeLedger(PathLayout(tmp_path / "home")).list_atoms()
    lessons = [atom for atom in atoms if atom.kind == "lesson"]
    assert lessons
    assert any("该任务需要工具：shell" in atom.statement for atom in lessons)
    assert lessons[0].support == 2


def test_observe_consolidates_when_buffer_is_full(tmp_path) -> None:
    learner = _learner(tmp_path, batch_size=4)
    first = learner.observe(
        [_item("human", "部署 服务 失败 排查 端口"), _item("ai", "端口 被 占用 需要 换 端口")]
    )
    assert first is not None and first.delta is None
    assert first.buffered == 2
    second = learner.observe(
        [_item("human", "部署 服务 再次 失败 端口"), _item("ai", "端口 冲突 需要 检查 端口")]
    )
    assert second is not None
    assert second.delta is not None
    assert second.delta["iteration"] == 1
    assert second.delta["added"]
    assert learner.pending() == 0

    atoms = KnowledgeLedger(PathLayout(tmp_path / "home")).list_atoms()
    assert atoms
    assert any("部署" in atom.statement for atom in atoms)


def test_short_turns_are_skipped(tmp_path) -> None:
    learner = _learner(tmp_path, min_chars=40)
    assert learner.observe([_item("human", "hi"), _item("ai", "hello")]) is None
    assert learner.pending() == 0


def test_failed_turn_is_marked_and_keeps_failure_lesson(tmp_path) -> None:
    learner = _learner(tmp_path)
    result = learner.observe(
        [_item("human", "部署 服务 失败 排查"), _item("ai", "连接被拒绝")],
        failed=True,
    )
    assert result is not None
    assert result.success is False
    episode = CognitiveMemory(PathLayout(tmp_path / "home")).list_episodes()[0]
    assert episode.success is False
    assert "failed" in episode.tags
    assert any("未成功" in lesson for lesson in episode.lessons)


def test_successful_turn_reinforces_recalled_episodes(tmp_path) -> None:
    paths = PathLayout(tmp_path / "home")
    memory = CognitiveMemory(paths, clock=lambda: 1000)
    seeded = memory.remember(
        task="部署 服务 失败 排查",
        outcome="端口被占用",
        lessons=("先检查端口占用",),
    )
    learner = AutoLearner(
        paths,
        memory=memory,
        ledger=KnowledgeLedger(paths, clock=lambda: 1000),
        batch_size=99,
        min_chars=0,
        clock=lambda: 1000,
    )
    items = [
        _item("human", "部署 服务 失败 排查"),
        _item("ai", "端口被占用，先换端口再重试"),
    ]
    learner.observe(items)
    stored = {episode.id: episode for episode in memory.list_episodes(limit=100)}
    assert stored[seeded.id].uses == 1

    # A failed turn does not credit the episodes it recalled.
    learner.observe(items, failed=True)
    stored = {episode.id: episode for episode in memory.list_episodes(limit=100)}
    assert stored[seeded.id].uses == 1


def test_flush_with_empty_buffer_is_a_noop(tmp_path) -> None:
    assert _learner(tmp_path).flush() is None


def test_autolearn_switch(monkeypatch) -> None:
    monkeypatch.delenv("HAPPYCLAW_COGNITION_AUTOLEARN", raising=False)
    assert autolearn_enabled() is True
    monkeypatch.setenv("HAPPYCLAW_COGNITION_AUTOLEARN", "0")
    assert autolearn_enabled() is False
