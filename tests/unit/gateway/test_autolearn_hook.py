"""The post-turn hook that feeds finished turns into the cognitive layer."""

from __future__ import annotations

import json
from types import SimpleNamespace

from happyclaw.infra.cognition.memory import CognitiveMemory
from happyclaw.infra.db.repos.thread_messages import ThreadMessageInput
from happyclaw.infra.gateway.process.processor.history import HistoryMixin
from happyclaw.infra.utils.paths import PathLayout


class _Stub(HistoryMixin):
    """Only the two attributes ``_auto_learn_turn`` reads."""

    def __init__(self, paths: object, agent_id: str = "a1") -> None:
        self._agent_manager = SimpleNamespace(paths=paths)
        self._agent_id = agent_id

    def _thread_agent_id(self, thread_id: str) -> str:
        return self._agent_id


def _items() -> list[ThreadMessageInput]:
    def item(role: str, text: str) -> ThreadMessageInput:
        return ThreadMessageInput(
            message_id=None,
            role=role,
            message_json=json.dumps(
                {"type": role, "data": {"content": text, "additional_kwargs": {}}},
                ensure_ascii=False,
            ),
            created_at=1000,
        )

    return [
        item("human", "部署 服务 失败 排查 端口 占用 情况 并 给出 修复 步骤"),
        item("ai", "端口被占用，先换端口再重试；如果仍然失败，检查防火墙规则"),
    ]


def test_hook_records_episode(tmp_path) -> None:
    paths = PathLayout(tmp_path / "home")
    _Stub(paths)._auto_learn_turn("t1", _items(), failed=False)

    episodes = CognitiveMemory(paths).list_episodes()
    assert len(episodes) == 1
    assert episodes[0].task.startswith("部署 服务 失败")
    assert episodes[0].agent_id == "a1"


def test_hook_marks_failed_turn(tmp_path) -> None:
    paths = PathLayout(tmp_path / "home")
    _Stub(paths)._auto_learn_turn("t1", _items(), failed=True)

    episodes = CognitiveMemory(paths).list_episodes()
    assert episodes and episodes[0].success is False


def test_hook_ignores_non_pathlayout(tmp_path) -> None:
    # MagicMock-style agent managers expose ``paths`` as a mock, not a layout.
    _Stub(SimpleNamespace(root=tmp_path))._auto_learn_turn("t1", _items(), failed=False)
    assert not (tmp_path / "cognition").exists()


def test_hook_respects_switch(tmp_path, monkeypatch) -> None:
    monkeypatch.setenv("HAPPYCLAW_COGNITION_AUTOLEARN", "0")
    paths = PathLayout(tmp_path / "home")
    _Stub(paths)._auto_learn_turn("t1", _items(), failed=False)
    assert CognitiveMemory(paths).list_episodes() == []
