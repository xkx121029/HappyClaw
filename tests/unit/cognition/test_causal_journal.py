"""Causal journal: real turns supply the observations the causal graph uses."""

from __future__ import annotations

import json

from happyclaw.infra.cognition.autolearn import AutoLearner, digest_turn
from happyclaw.infra.cognition.causal_journal import CausalJournal, CausalObservation
from happyclaw.infra.cognition.memory import CognitiveMemory
from happyclaw.infra.cognition.service import CognitionService
from happyclaw.infra.db.repos.thread_messages import ThreadMessageInput
from happyclaw.infra.utils.paths import PathLayout


def _item(
    role: str,
    content: object,
    *,
    created_at: int = 1000,
    extra: dict | None = None,
    tools: list | None = None,
) -> ThreadMessageInput:
    data: dict = {"content": content, "additional_kwargs": extra or {}}
    if tools is not None:
        data["tool_calls"] = tools
    return ThreadMessageInput(
        message_id=None,
        role=role,
        message_json=json.dumps({"type": role, "data": data}, ensure_ascii=False),
        created_at=created_at,
    )


def _journal(tmp_path, *, max_observations: int = 500) -> CausalJournal:
    return CausalJournal(
        PathLayout(tmp_path / "home"),
        max_observations=max_observations,
        clock=lambda: 1000,
    )


def test_record_and_read_roundtrip(tmp_path) -> None:
    journal = _journal(tmp_path)
    assert journal.record([CausalObservation("工具 shell", "任务失败", 10.0, 20.0)]) == 1
    stored = journal.observations()
    assert len(stored) == 1
    assert stored[0].cause == "工具 shell"
    assert stored[0].effect == "任务失败"
    assert stored[0].cause_ts == 10.0
    assert journal.stats() == {"observations": 1, "causes": 1, "effects": 1}


def test_cap_keeps_only_the_most_recent(tmp_path) -> None:
    journal = _journal(tmp_path, max_observations=2)
    journal.record([CausalObservation(f"c{index}", "e", index, index + 1) for index in range(4)])
    causes = [item.cause for item in journal.observations()]
    assert causes == ["c2", "c3"]


def test_blank_observations_are_ignored(tmp_path) -> None:
    journal = _journal(tmp_path)
    journal.record([CausalObservation("", "e"), CausalObservation("   ", "e")])
    assert journal.observations() == []


def test_corrupt_journal_is_ignored(tmp_path) -> None:
    journal = _journal(tmp_path)
    path = tmp_path / "home" / "cognition" / "causal" / "journal.json"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text('{"observations": "nope"}', encoding="utf-8")
    assert journal.observations() == []
    journal.record([CausalObservation("c", "e", 1, 2)])
    assert len(journal.observations()) == 1


def test_digest_emits_tool_and_error_associations() -> None:
    items = [
        _item("human", "部署 服务 失败", created_at=100),
        _item("ai", "", created_at=101, tools=[{"name": "shell", "args": {}}]),
        _item(
            "ai",
            "连接被拒绝",
            created_at=105,
            extra={"happyclaw_stream_error": True},
        ),
    ]
    digest = digest_turn(items)
    assert digest is not None
    observations = digest.causal_observations()
    causes = {item.cause for item in observations}
    assert "工具 shell" in causes
    assert "连接被拒绝" in causes
    assert all(item.effect == "任务失败" for item in observations)
    assert all(item.cause_ts == 100.0 and item.effect_ts == 105.0 for item in observations)


def test_success_turn_maps_tools_to_success() -> None:
    digest = digest_turn(
        [
            _item("human", "部署 服务", created_at=200),
            _item("ai", "", created_at=201, tools=[{"name": "shell", "args": {}}]),
            _item("ai", "完成", created_at=204),
        ]
    )
    assert digest is not None
    observations = digest.causal_observations()
    assert len(observations) == 1
    assert observations[0].effect == "任务成功"


def test_autolearn_writes_to_the_journal(tmp_path) -> None:
    paths = PathLayout(tmp_path / "home")
    learner = AutoLearner(
        paths,
        memory=CognitiveMemory(paths, clock=lambda: 1000),
        batch_size=99,
        min_chars=0,
        clock=lambda: 1000,
    )
    learner.observe(
        [
            _item("human", "部署 服务 失败", created_at=100),
            _item("ai", "", created_at=101, tools=[{"name": "shell", "args": {}}]),
            _item("ai", "连接被拒绝", created_at=105, extra={"happyclaw_stream_error": True}),
        ],
        failed=True,
    )
    causes = {item.cause for item in CausalJournal(paths).observations()}
    assert "工具 shell" in causes
    assert "连接被拒绝" in causes


def test_service_answers_from_the_journal(tmp_path) -> None:
    paths = PathLayout(tmp_path / "home")
    learner = AutoLearner(
        paths,
        memory=CognitiveMemory(paths, clock=lambda: 1000),
        batch_size=99,
        min_chars=0,
        clock=lambda: 1000,
    )
    for index in range(3):
        learner.observe(
            [
                _item("human", f"部署 服务 失败 第 {index} 次", created_at=100 + index * 10),
                _item(
                    "ai", "", created_at=101 + index * 10, tools=[{"name": "shell", "args": {}}]
                ),
                _item(
                    "ai",
                    "连接被拒绝",
                    created_at=105 + index * 10,
                    extra={"happyclaw_stream_error": True},
                ),
            ],
            failed=True,
        )

    service = CognitionService(paths)
    result = service.causal_from_journal(cause="工具 shell", query="effects")
    effects = {item["effect"] for item in result["result"]["effects"]}
    assert "任务失败" in effects
    assert result["edges"]


def test_service_reports_an_empty_journal(tmp_path) -> None:
    service = CognitionService(PathLayout(tmp_path / "home"))
    result = service.causal_from_journal(cause="工具 shell")
    assert result["edges"] == []
    assert "因果日志为空" in result["note"]


def test_journal_rules_skip_weak_edges(tmp_path) -> None:
    journal = _journal(tmp_path)
    journal.record([CausalObservation("工具 shell", "任务失败", 10.0, 20.0) for _ in range(3)])
    rules = journal.rules()
    assert len(rules) == 1
    assert rules[0].premises == ("工具 shell",)
    assert rules[0].conclusion == "任务失败"
    assert rules[0].id.startswith("causal-")
    assert "3 次回合观测" in rules[0].explanation

    # A single observation is below min_support, so no rule is induced.
    assert journal.rules(min_support=5) == ()
    assert journal.rules(min_strength=1.01) == ()


def test_journal_risks_only_report_failures(tmp_path) -> None:
    journal = _journal(tmp_path)
    journal.record(
        [CausalObservation("工具 shell", "任务失败", 10.0, 20.0) for _ in range(3)]
        + [CausalObservation("工具 read", "任务成功", 10.0, 20.0) for _ in range(3)]
    )

    risks = journal.risks()
    assert [edge.cause for edge in risks] == ["工具 shell"]
    assert risks[0].effect == "任务失败"
    assert journal.risks(min_strength=1.01) == []


def test_service_answers_risks_from_the_journal(tmp_path) -> None:
    paths = PathLayout(tmp_path / "home")
    CausalJournal(paths).record(
        [CausalObservation("工具 shell", "任务失败", 10.0, 20.0) for _ in range(3)]
    )
    service = CognitionService(paths)
    result = service.causal_from_journal(cause="工具 shell", query="risks")
    assert result["result"]["risks"][0]["cause"] == "工具 shell"
    assert result["result"]["risks"][0]["observations"] == 3


def test_service_reports_no_risks_for_an_empty_journal(tmp_path) -> None:
    service = CognitionService(PathLayout(tmp_path / "home"))
    result = service.causal_from_journal(cause="工具 shell", query="risks")
    assert result["result"] == {"risks": []}


def test_think_uses_journal_rules(tmp_path) -> None:
    paths = PathLayout(tmp_path / "home")
    CausalJournal(paths).record(
        [CausalObservation("工具 shell", "任务失败", 10.0, 20.0) for _ in range(3)]
    )
    service = CognitionService(paths)
    result = service.think(
        "检查工具",
        facts=("工具 shell",),
        goal="任务失败",
        use_memory=False,
        use_knowledge=False,
        use_causal=True,
    )
    assert result.chain is not None
    assert result.chain["complete"] is True
    assert result.chain["steps"][0]["rule_id"].startswith("causal-")

    # Without the flag the learned rule is not available.
    plain = service.think(
        "检查工具",
        facts=("工具 shell",),
        goal="任务失败",
        use_memory=False,
        use_knowledge=False,
    )
    assert plain.chain is not None
    assert plain.chain["complete"] is False
