"""Agent tools: recall, explainable reasoning and remembering."""

from __future__ import annotations

import json

from happyclaw.infra.cognition.service import CognitionService
from happyclaw.infra.cognition.tools import (
    COGNITION_CAUSAL_TOOL,
    COGNITION_GAPS_TOOL,
    COGNITION_PERCEIVE_TOOL,
    COGNITION_PLAN_TOOL,
    COGNITION_REASON_TOOL,
    COGNITION_RECALL_TOOL,
    COGNITION_REMEMBER_TOOL,
    build_cognition_tools,
)
from happyclaw.infra.utils.paths import PathLayout


def _tools(tmp_path) -> dict:
    tools = build_cognition_tools(paths=PathLayout(tmp_path / "home"), agent_id="main")
    return {tool.name: tool for tool in tools}


def test_bundle_exposes_seven_tools(tmp_path) -> None:
    tools = _tools(tmp_path)
    assert set(tools) == {
        COGNITION_PERCEIVE_TOOL,
        COGNITION_PLAN_TOOL,
        COGNITION_RECALL_TOOL,
        COGNITION_REASON_TOOL,
        COGNITION_REMEMBER_TOOL,
        COGNITION_CAUSAL_TOOL,
        COGNITION_GAPS_TOOL,
    }


def test_reason_tool_returns_explainable_chain(tmp_path) -> None:
    tools = _tools(tmp_path)
    payload = json.loads(
        tools[COGNITION_REASON_TOOL].invoke(
            {
                "facts": ["下雨"],
                "rules": [
                    {"id": "r1", "premises": ["下雨"], "conclusion": "地面湿"},
                    {"id": "r2", "premises": ["地面湿"], "conclusion": "路滑"},
                ],
                "goal": "路滑",
            }
        )
    )
    assert payload["status"] == "ok"
    assert payload["chain"]["complete"] is True
    assert [step["rule_id"] for step in payload["chain"]["steps"]] == ["r1", "r2"]
    assert "结论" in payload["answer"]
    assert payload["chain"]["explanation"]


def test_reason_tool_reports_missing_premises(tmp_path) -> None:
    tools = _tools(tmp_path)
    payload = json.loads(
        tools[COGNITION_REASON_TOOL].invoke(
            {
                "facts": ["服务器 内存 高"],
                "rules": [
                    {
                        "id": "r1",
                        "premises": ["服务器 内存 高", "阈值 已超"],
                        "conclusion": "需要 扩容",
                    }
                ],
                "goal": "需要 扩容",
            }
        )
    )
    assert payload["status"] == "ok"
    assert payload["chain"]["complete"] is False
    assert payload["gaps"][0]["missing"] == ["阈值 已超"]
    assert "阈值 已超" in payload["gaps"][0]["explanation"]


def test_gaps_tool_surfaces_what_reasoning_missed(tmp_path) -> None:
    tools = _tools(tmp_path)
    tools[COGNITION_REASON_TOOL].invoke(
        {
            "facts": ["服务器 内存 高"],
            "rules": [
                {
                    "id": "r1",
                    "premises": ["服务器 内存 高", "阈值 已超"],
                    "conclusion": "需要 扩容",
                }
            ],
            "goal": "需要 扩容",
        }
    )

    payload = json.loads(tools[COGNITION_GAPS_TOOL].invoke({}))

    assert payload["status"] == "ok"
    assert payload["stats"]["open"] == 1
    assert payload["open"][0]["goal"] == "需要 扩容"
    assert payload["open"][0]["missing"] == ["阈值 已超"]


def test_gaps_tool_is_empty_without_gaps(tmp_path) -> None:
    tools = _tools(tmp_path)
    payload = json.loads(tools[COGNITION_GAPS_TOOL].invoke({}))

    assert payload["status"] == "ok"
    assert payload["open"] == []
    assert payload["stats"]["total"] == 0


def test_remember_then_recall_transfers_lessons(tmp_path) -> None:
    tools = _tools(tmp_path)
    remembered = json.loads(
        tools[COGNITION_REMEMBER_TOOL].invoke(
            {
                "task": "部署 服务 失败 排查",
                "outcome": "端口被占用",
                "lessons": ["先检查端口占用"],
                "success": True,
            }
        )
    )
    assert remembered["status"] == "ok"
    assert remembered["episode_id"]

    recalled = json.loads(
        tools[COGNITION_RECALL_TOOL].invoke({"task": "部署 新服务 失败", "k": 3})
    )
    assert recalled["status"] == "ok"
    assert "先检查端口占用" in recalled["lessons"]


def test_recall_without_history_reports_empty(tmp_path) -> None:
    tools = _tools(tmp_path)
    recalled = json.loads(
        tools[COGNITION_RECALL_TOOL].invoke({"task": "一个全新的任务", "k": 3})
    )
    assert recalled["status"] == "ok"
    assert recalled["lessons"] == []
    assert "没有相似历史经验或相关知识" in recalled["note"]


def test_reason_tool_reports_errors_as_text(tmp_path) -> None:
    tools = _tools(tmp_path)
    payload = json.loads(
        tools[COGNITION_REASON_TOOL].invoke(
            {
                "facts": ["a"],
                "rules": [
                    {
                        "id": "r1",
                        "premises": ["a"],
                        "conclusion": "b",
                        "confidence": "not-a-number",
                    }
                ],
                "goal": "b",
            }
        )
    )
    assert payload["status"] == "error"


def test_causal_tool_returns_intervention_effects(tmp_path) -> None:
    tools = _tools(tmp_path)
    observations = []
    for _ in range(3):
        observations.append(
            {"cause": "内存 泄漏", "effect": "服务 重启", "cause_ts": 1, "effect_ts": 2}
        )
        observations.append(
            {"cause": "服务 重启", "effect": "请求 失败", "cause_ts": 2, "effect_ts": 3}
        )
    payload = json.loads(
        tools[COGNITION_CAUSAL_TOOL].invoke(
            {"observations": observations, "cause": "内存 泄漏", "query": "intervene"}
        )
    )
    assert payload["status"] == "ok"
    effects = {item["effect"]: item["strength"] for item in payload["result"]["effects"]}
    assert "服务 重启" in effects
    assert "请求 失败" in effects
    assert payload["edges"]


def test_causal_tool_can_read_the_journal(tmp_path) -> None:
    from happyclaw.infra.cognition.causal_journal import CausalJournal, CausalObservation

    CausalJournal(PathLayout(tmp_path / "home")).record(
        [CausalObservation("工具 shell", "任务失败", 10.0, 20.0) for _ in range(3)]
    )
    tools = _tools(tmp_path)
    payload = json.loads(
        tools[COGNITION_CAUSAL_TOOL].invoke({"cause": "工具 shell", "use_journal": True})
    )
    assert payload["status"] == "ok"
    assert {item["effect"] for item in payload["result"]["effects"]} == {"任务失败"}


def test_causal_tool_explains_an_effect_from_a_root_cause(tmp_path) -> None:
    tools = _tools(tmp_path)
    observations = [
        {"cause": "内存 泄漏", "effect": "服务 重启", "cause_ts": 1, "effect_ts": 2}
        for _ in range(3)
    ] + [
        {"cause": "服务 重启", "effect": "请求 失败", "cause_ts": 2, "effect_ts": 3}
        for _ in range(3)
    ]
    payload = json.loads(
        tools[COGNITION_CAUSAL_TOOL].invoke(
            {
                "observations": observations,
                "cause": "请求 失败",
                "query": "explain",
                "effect": "请求 失败",
            }
        )
    )
    assert payload["status"] == "ok"
    path = payload["result"]["path"]
    assert path["cause"] == "内存 泄漏"
    assert [step["effect"] for step in path["steps"]] == ["服务 重启", "请求 失败"]
    assert "最强因果链" in path["explanation"]


def test_causal_tool_explains_from_the_journal(tmp_path) -> None:
    from happyclaw.infra.cognition.causal_journal import CausalJournal, CausalObservation

    CausalJournal(PathLayout(tmp_path / "home")).record(
        [CausalObservation("工具 shell", "任务失败", 10.0, 20.0) for _ in range(3)]
    )
    tools = _tools(tmp_path)
    payload = json.loads(
        tools[COGNITION_CAUSAL_TOOL].invoke(
            {
                "cause": "任务失败",
                "query": "explain",
                "effect": "任务失败",
                "use_journal": True,
            }
        )
    )
    assert payload["status"] == "ok"
    assert payload["result"]["path"]["cause"] == "工具 shell"


def test_causal_tool_reports_risks_from_the_journal(tmp_path) -> None:
    from happyclaw.infra.cognition.causal_journal import CausalJournal, CausalObservation

    CausalJournal(PathLayout(tmp_path / "home")).record(
        [CausalObservation("工具 shell", "任务失败", 10.0, 20.0) for _ in range(3)]
    )
    tools = _tools(tmp_path)
    payload = json.loads(
        tools[COGNITION_CAUSAL_TOOL].invoke(
            {"cause": "工具 shell", "query": "risks", "use_journal": True}
        )
    )
    assert payload["status"] == "ok"
    assert payload["result"]["risks"][0]["cause"] == "工具 shell"
    assert payload["result"]["risks"][0]["observations"] == 3


def test_reason_tool_can_use_journal_rules(tmp_path) -> None:
    from happyclaw.infra.cognition.causal_journal import CausalJournal, CausalObservation

    CausalJournal(PathLayout(tmp_path / "home")).record(
        [CausalObservation("工具 shell", "任务失败", 10.0, 20.0) for _ in range(3)]
    )
    tools = _tools(tmp_path)
    payload = json.loads(
        tools[COGNITION_REASON_TOOL].invoke(
            {
                "facts": ["工具 shell"],
                "rules": [],
                "goal": "任务失败",
                "use_causal": True,
            }
        )
    )
    assert payload["status"] == "ok"
    assert payload["chain"]["complete"] is True
    assert payload["chain"]["steps"][0]["rule_id"].startswith("causal-")


def test_perceive_tool_fuses_thread_attachments(tmp_path, monkeypatch) -> None:
    from types import SimpleNamespace

    rows = [
        SimpleNamespace(
            seq=1,
            message_id="m1",
            message_json=json.dumps(
                {
                    "role": "user",
                    "content": [
                        {"type": "text", "text": "服务器 内存 告警"},
                        {
                            "type": "image_url",
                            "image_url": {"url": "http://x/mem.png"},
                            "alt": "服务器 内存 监控 截图",
                        },
                    ],
                }
            ),
        ),
        SimpleNamespace(
            seq=2,
            message_id="m2",
            message_json=json.dumps({"role": "user", "content": "需要 扩容"}),
        ),
    ]

    class FakeRepo:
        def head(self, thread_id: str) -> int:
            return 2

        def range_rows(self, thread_id: str, start: int, end: int):
            return rows

    monkeypatch.setattr(
        "happyclaw.infra.cognition.tools.current_session_scope",
        lambda *, tool: SimpleNamespace(thread_id="thr-1"),
    )
    tools = {
        tool.name: tool
        for tool in build_cognition_tools(
            paths=PathLayout(tmp_path / "home"),
            agent_id="main",
            thread_messages=FakeRepo(),
        )
    }
    payload = json.loads(tools[COGNITION_PERCEIVE_TOOL].invoke({"limit": 10}))
    assert payload["status"] == "ok"
    assert payload["percepts"] == 3
    assert payload["coverage"] == {"text": 2, "image": 1}
    assert "服务器 内存 告警" in payload["text"]
    # Cross-modal associations come back as ready-to-use reasoning premises.
    assert payload["facts"]
    assert any("内存" in fact for fact in payload["facts"])


def test_perceive_tool_reports_cross_modal_conflicts(tmp_path, monkeypatch) -> None:
    from types import SimpleNamespace

    rows = [
        SimpleNamespace(
            seq=1,
            message_id="m1",
            message_json=json.dumps(
                {
                    "role": "user",
                    "content": [
                        {"type": "text", "text": "服务器 内存 使用率 98%"},
                        {
                            "type": "image_url",
                            "image_url": {"url": "http://x/mem.png"},
                            "alt": "监控截图：服务器 内存 使用率 62%",
                        },
                    ],
                }
            ),
        )
    ]

    class FakeRepo:
        def head(self, thread_id: str) -> int:
            return 1

        def range_rows(self, thread_id: str, start: int, end: int):
            return rows

    monkeypatch.setattr(
        "happyclaw.infra.cognition.tools.current_session_scope",
        lambda *, tool: SimpleNamespace(thread_id="thr-1"),
    )
    tools = {
        tool.name: tool
        for tool in build_cognition_tools(
            paths=PathLayout(tmp_path / "home"),
            agent_id="main",
            thread_messages=FakeRepo(),
        )
    }
    payload = json.loads(tools[COGNITION_PERCEIVE_TOOL].invoke({"limit": 10}))
    assert payload["status"] == "ok"
    assert payload["conflicts"][0]["entity"] == "使用率"
    assert "「使用率」在 text 与 image 上数值不一致" in payload["facts"]


def test_recall_tool_skips_retired_lessons(tmp_path) -> None:
    service = CognitionService(PathLayout(tmp_path / "home"))
    service.remember(
        task="部署 服务 失败 排查",
        outcome="端口被占用",
        lessons=("先检查端口占用", "再回滚发布"),
    )
    for _ in range(3):
        service.feedback.record(["先检查端口占用"], success=False)

    tools = _tools(tmp_path)
    payload = json.loads(
        tools[COGNITION_RECALL_TOOL].invoke({"task": "部署 新服务 失败"})
    )
    assert payload["status"] == "ok"
    assert payload["lessons"] == ["再回滚发布"]


def test_perceive_tool_without_repo_reports_error(tmp_path) -> None:
    tools = _tools(tmp_path)
    payload = json.loads(tools[COGNITION_PERCEIVE_TOOL].invoke({"limit": 5}))
    assert payload["status"] == "error"


def test_plan_tool_returns_ordered_steps(tmp_path) -> None:
    tools = _tools(tmp_path)
    payload = json.loads(
        tools[COGNITION_PLAN_TOOL].invoke({"task": "部署 新服务 失败"})
    )
    assert payload["status"] == "ok"
    assert [step["id"] for step in payload["steps"]][-2:] == ["execute", "record"]
