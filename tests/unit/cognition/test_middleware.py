"""Cognitive context middleware: recalled lessons reach the model unprompted."""

from __future__ import annotations

from typing import Any

from langchain.agents.middleware import ModelRequest
from langchain_core.messages import AIMessage, HumanMessage, SystemMessage

from happyclaw.infra.cognition.knowledge import KnowledgeLedger
from happyclaw.infra.cognition.memory import CognitiveMemory
from happyclaw.infra.cognition.middleware import (
    CognitionContextMiddleware,
    cognition_context_enabled,
    is_first_model_call,
    last_human_text,
)
from happyclaw.infra.cognition.planner import StepOutcome
from happyclaw.infra.cognition.reasoning import Rule
from happyclaw.infra.cognition.service import CognitionService
from happyclaw.infra.utils.paths import PathLayout


def _request(messages: list[Any], system: str | None = "基础提示") -> ModelRequest[Any]:
    return ModelRequest(
        model=object(),  # type: ignore[arg-type]
        messages=messages,
        system_message=SystemMessage(content=system) if system is not None else None,
    )


def _middleware(tmp_path) -> CognitionContextMiddleware:
    return CognitionContextMiddleware(paths=PathLayout(tmp_path / "home"), agent_id="a1")


def test_last_human_text_reads_blocks() -> None:
    messages = [
        HumanMessage(content="旧 问题"),
        AIMessage(content="旧 回答"),
        HumanMessage(content=[{"type": "text", "text": "新 问题"}]),
    ]
    assert last_human_text(messages) == "新 问题"
    assert last_human_text([AIMessage(content="只有回答")]) == ""


def test_is_first_model_call_only_for_a_trailing_human_message() -> None:
    assert is_first_model_call([HumanMessage(content="q")]) is True
    assert is_first_model_call([HumanMessage(content="q"), AIMessage(content="a")]) is False
    assert is_first_model_call([]) is False


def test_brief_is_empty_without_memory_or_knowledge(tmp_path) -> None:
    assert _middleware(tmp_path).brief("部署 服务 失败") == ""


def test_brief_injects_a_reasoning_gap_about_the_task(tmp_path) -> None:
    paths = PathLayout(tmp_path / "home")
    CognitionService(paths).think(
        "判断 扩容",
        facts=("现有 数据",),
        rules=(Rule.of("r1", ("现有 数据", "集群 余量"), "需要 扩容", 0.9),),
        goal="需要 扩容",
    )

    brief = CognitionContextMiddleware(paths=paths, agent_id="a1").brief(
        "现在 需要 扩容 吗"
    )

    assert "推理缺口" in brief
    assert "集群 余量" in brief
    assert "追问" in brief


def test_brief_skips_gaps_unrelated_to_the_task(tmp_path) -> None:
    paths = PathLayout(tmp_path / "home")
    CognitionService(paths).think(
        "判断 扩容",
        facts=("现有 数据",),
        rules=(Rule.of("r1", ("现有 数据", "集群 余量"), "需要 扩容", 0.9),),
        goal="需要 扩容",
    )

    # The gap is agent-wide; a task with no shared token must not inherit it.
    assert CognitionContextMiddleware(paths=paths, agent_id="a1").brief(
        "整理 文档 结构"
    ) == ""


def test_brief_renders_lessons_and_knowledge(tmp_path) -> None:
    paths = PathLayout(tmp_path / "home")
    CognitiveMemory(paths).remember(
        task="部署 服务 失败 排查",
        outcome="端口被占用",
        lessons=("先检查端口占用",),
    )
    KnowledgeLedger(paths).iterate(["部署 失败 重试 日志", "部署 失败 回滚 日志"])

    brief = CognitionContextMiddleware(paths=paths, agent_id="a1").brief("部署 新服务 失败")
    assert "认知上下文" in brief
    assert "先检查端口占用" in brief
    assert "部署 失败" in brief


def test_brief_orders_lessons_by_feedback(tmp_path) -> None:
    paths = PathLayout(tmp_path / "home")
    service = CognitionService(paths)
    service.remember(
        task="部署 服务 失败 排查",
        outcome="端口被占用",
        lessons=("先检查端口占用", "再回滚发布"),
    )
    service.feedback.record(["先检查端口占用"], success=False)
    service.feedback.record(["先检查端口占用"], success=False)

    brief = CognitionContextMiddleware(paths=paths, agent_id="a1").brief("部署 新服务 失败")
    assert brief.index("再回滚发布") < brief.index("先检查端口占用")


def test_brief_leads_with_causal_risks(tmp_path) -> None:
    from happyclaw.infra.cognition.causal_journal import CausalJournal, CausalObservation

    paths = PathLayout(tmp_path / "home")
    CausalJournal(paths).record(
        [CausalObservation("工具 shell", "任务失败", 10.0, 20.0) for _ in range(3)]
    )
    CognitiveMemory(paths).remember(
        task="部署 服务 失败 排查",
        outcome="端口被占用",
        lessons=("先检查端口占用",),
    )

    brief = CognitionContextMiddleware(paths=paths, agent_id="a1").brief("部署 新服务 失败")
    assert "风险提示" in brief
    assert "工具 shell" in brief
    # Warnings must come before advice so the character cap cannot drop them.
    assert brief.index("风险提示") < brief.index("可复用经验")


def test_brief_omits_risks_without_enough_evidence(tmp_path) -> None:
    from happyclaw.infra.cognition.causal_journal import CausalJournal, CausalObservation

    paths = PathLayout(tmp_path / "home")
    CausalJournal(paths).record([CausalObservation("工具 shell", "任务失败", 10.0, 20.0)])
    CognitiveMemory(paths).remember(
        task="部署 服务 失败 排查",
        outcome="端口被占用",
        lessons=("先检查端口占用",),
    )

    brief = CognitionContextMiddleware(paths=paths, agent_id="a1").brief("部署 新服务 失败")
    assert "风险提示" not in brief


def test_brief_leads_with_the_open_plan(tmp_path) -> None:
    paths = PathLayout(tmp_path / "home")
    service = CognitionService(paths)
    stored = service.save_plan(service.plan("部署 新服务 失败"))
    service.track_stored(stored.id, [StepOutcome("execute")])

    brief = CognitionContextMiddleware(paths=paths, agent_id="a1").brief("部署 新服务 失败")
    assert "未完成的计划" in brief
    assert "部署 新服务 失败" in brief
    # The next step is the actionable part: it says where the task stopped.
    assert "下一步：record" in brief


def test_brief_omits_finished_plans(tmp_path) -> None:
    paths = PathLayout(tmp_path / "home")
    service = CognitionService(paths)
    stored = service.save_plan(service.plan("部署 新服务 失败"))
    service.track_stored(stored.id, [StepOutcome(step.id) for step in stored.plan.steps])

    assert CognitionContextMiddleware(paths=paths, agent_id="a1").brief("部署 新服务 失败") == ""


def test_with_brief_appends_to_system_message(tmp_path) -> None:
    paths = PathLayout(tmp_path / "home")
    CognitiveMemory(paths).remember(
        task="部署 服务 失败 排查",
        outcome="端口被占用",
        lessons=("先检查端口占用",),
    )
    middleware = CognitionContextMiddleware(paths=paths, agent_id="a1")
    request = _request([HumanMessage(content="部署 新服务 失败")])

    updated = middleware._with_brief(request)
    assert updated is not request
    assert updated.system_message is not None
    content = updated.system_message.content
    assert content.startswith("基础提示")
    assert "先检查端口占用" in content


def test_with_brief_skips_later_model_calls(tmp_path) -> None:
    paths = PathLayout(tmp_path / "home")
    CognitiveMemory(paths).remember(
        task="部署 服务 失败 排查",
        outcome="端口被占用",
        lessons=("先检查端口占用",),
    )
    middleware = CognitionContextMiddleware(paths=paths, agent_id="a1")
    request = _request([HumanMessage(content="部署 新服务 失败"), AIMessage(content="处理中")])

    assert middleware._with_brief(request) is request


def test_with_brief_respects_switch(tmp_path, monkeypatch) -> None:
    monkeypatch.setenv("HAPPYCLAW_COGNITION_CONTEXT", "0")
    assert cognition_context_enabled() is False
    paths = PathLayout(tmp_path / "home")
    CognitiveMemory(paths).remember(
        task="部署 服务 失败 排查",
        outcome="端口被占用",
        lessons=("先检查端口占用",),
    )
    request = _request([HumanMessage(content="部署 新服务 失败")])
    middleware = CognitionContextMiddleware(paths=paths, agent_id="a1")
    assert middleware._with_brief(request) is request


def test_with_brief_survives_recall_failure(tmp_path, monkeypatch) -> None:
    middleware = _middleware(tmp_path)

    def _boom(_task: str) -> str:
        raise RuntimeError("store unavailable")

    monkeypatch.setattr(middleware, "brief", _boom)
    request = _request([HumanMessage(content="部署 新服务 失败")])
    assert middleware._with_brief(request) is request


def test_wrap_model_call_hands_the_brief_to_the_handler(tmp_path) -> None:
    paths = PathLayout(tmp_path / "home")
    CognitiveMemory(paths).remember(
        task="部署 服务 失败 排查",
        outcome="端口被占用",
        lessons=("先检查端口占用",),
    )
    middleware = CognitionContextMiddleware(paths=paths, agent_id="a1")
    seen: dict[str, Any] = {}

    def handler(request: ModelRequest[Any]) -> str:
        seen["system"] = request.system_message.content if request.system_message else ""
        return "model-response"

    result = middleware.wrap_model_call(
        _request([HumanMessage(content="部署 新服务 失败")]), handler
    )
    assert result == "model-response"
    assert "先检查端口占用" in seen["system"]


async def test_awrap_model_call_hands_the_brief_to_the_handler(tmp_path) -> None:
    paths = PathLayout(tmp_path / "home")
    CognitiveMemory(paths).remember(
        task="部署 服务 失败 排查",
        outcome="端口被占用",
        lessons=("先检查端口占用",),
    )
    middleware = CognitionContextMiddleware(paths=paths, agent_id="a1")
    seen: dict[str, Any] = {}

    async def handler(request: ModelRequest[Any]) -> str:
        seen["system"] = request.system_message.content if request.system_message else ""
        return "model-response"

    result = await middleware.awrap_model_call(
        _request([HumanMessage(content="部署 新服务 失败")]), handler
    )
    assert result == "model-response"
    assert "先检查端口占用" in seen["system"]
