"""Integration tests: /api/cognition full turn."""

from __future__ import annotations

from typing import Any


async def test_cognition_status_and_capabilities(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent

    status = await client.get("/api/cognition/status", headers=auth)
    assert status.status_code == 200
    names = {item["name"] for item in status.json()["capabilities"]}
    assert {
        "multimodal-fusion",
        "episodic-memory",
        "knowledge-induction",
        "explainable-reasoning",
        "cognitive-benchmark",
    } <= names

    capabilities = await client.get("/api/cognition/capabilities", headers=auth)
    assert capabilities.status_code == 200
    assert all(item["healthy"] is True for item in capabilities.json()["capabilities"])


async def test_cognition_think_with_chain_and_percepts(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    response = await client.post(
        "/api/cognition/think",
        headers=auth,
        json={
            "task": "判断是否需要扩容",
            "percepts": [
                {"id": "p1", "modality": "text", "content": "监控显示内存使用率 98%"},
                {"id": "p2", "modality": "image", "content": "监控截图显示内存告警"},
            ],
            "facts": ["服务器 内存 高", "阈值 已超"],
            "rules": [
                {
                    "id": "r1",
                    "premises": ["服务器 内存 高", "阈值 已超"],
                    "conclusion": "需要 扩容",
                }
            ],
            "goal": "需要 扩容",
        },
    )
    assert response.status_code == 200
    body = response.json()
    assert body["chain"]["complete"] is True
    assert body["chain"]["steps"][0]["rule_id"] == "r1"
    assert "结论" in body["answer"]
    assert body["context"]["coverage"] == {"text": 1, "image": 1}
    assert "没有可融合的感知输入" not in body["warnings"]


async def test_cognition_think_reports_necessary_premises(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    response = await client.post(
        "/api/cognition/think",
        headers=auth,
        json={
            "task": "判断是否需要扩容",
            "facts": ["服务器 内存 高", "阈值 已超", "值班 在线"],
            "rules": [
                {
                    "id": "r1",
                    "premises": ["服务器 内存 高", "阈值 已超"],
                    "conclusion": "需要 扩容",
                },
                {"id": "r2", "premises": ["值班 在线"], "conclusion": "需要 扩容"},
            ],
            "goal": "需要 扩容",
        },
    )
    assert response.status_code == 200
    justification = response.json()["justification"]
    assert justification["complete"] is True
    # The chain cites r1's premises, but r2 reaches the goal without them.
    assert justification["necessary"] == []
    assert set(justification["redundant"]) == {"服务器 内存 高", "阈值 已超"}


async def test_cognition_knowledge_conflicts_are_arbitrated(
    env_with_main_agent: Any,
) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    first = await client.post(
        "/api/cognition/think",
        headers=auth,
        json={
            "task": "排查 磁盘 问题",
            "facts": ["磁盘 满"],
            "rules": [{"id": "r1", "premises": ["磁盘 满"], "conclusion": "需要 清理"}],
            "goal": "需要 清理",
        },
    )
    assert first.json()["derived"]
    second = await client.post(
        "/api/cognition/think",
        headers=auth,
        json={
            "task": "排查 磁盘 问题",
            "facts": ["磁盘 空"],
            "rules": [{"id": "r2", "premises": ["磁盘 空"], "conclusion": "不需要 清理"}],
            "goal": "不需要 清理",
        },
    )
    assert second.json()["derived"]

    conflicts = await client.get("/api/cognition/knowledge/conflicts", headers=auth)
    assert conflicts.status_code == 200
    rows = conflicts.json()["conflicts"]
    assert len(rows) == 1
    assert "互相否定" in rows[0]["explanation"]

    resolved = await client.post("/api/cognition/knowledge/resolve", headers=auth)
    assert resolved.status_code == 200
    assert len(resolved.json()["resolved"]) == 1
    after = await client.get("/api/cognition/knowledge/conflicts", headers=auth)
    assert after.json()["conflicts"] == []
    # The verdict is remembered, so the same statement returns weaker next time.
    knowledge = await client.get("/api/cognition/knowledge", headers=auth)
    assert knowledge.json()["stats"]["rejected"] == 1


async def test_cognition_knowledge_revalidate_retires_stale_conclusions(
    env_with_main_agent: Any,
) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    derived = await client.post(
        "/api/cognition/think",
        headers=auth,
        json={
            "task": "排查 磁盘 问题",
            "facts": ["磁盘 满"],
            "rules": [{"id": "r1", "premises": ["磁盘 满"], "conclusion": "磁盘 异常"}],
            "goal": "磁盘 异常",
        },
    )
    assert derived.json()["derived"]

    # The rule now concludes something else: the stored proof no longer holds.
    revalidated = await client.post(
        "/api/cognition/knowledge/revalidate",
        headers=auth,
        json={
            "rules": [{"id": "r1", "premises": ["磁盘 满"], "conclusion": "磁盘 正常"}]
        },
    )
    assert revalidated.status_code == 200
    body = revalidated.json()
    assert body["checked"] == 1
    assert [item["statement"] for item in body["retired"]] == ["磁盘 异常"]


async def test_cognition_questions_track_gaps_until_learning_closes_them(
    env_with_main_agent: Any,
) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    thought = await client.post(
        "/api/cognition/think",
        headers=auth,
        json={
            "task": "判断 是否 扩容",
            "facts": ["现有 数据"],
            "rules": [
                {
                    "id": "r1",
                    "premises": ["现有 数据", "集群 余量"],
                    "conclusion": "需要 扩容",
                }
            ],
            "goal": "需要 扩容",
        },
    )
    assert thought.status_code == 200
    # A gap that cannot be closed this turn is kept, not dropped.
    assert thought.json()["questions"]

    listed = await client.get("/api/cognition/knowledge/questions", headers=auth)
    body = listed.json()
    assert body["stats"]["open"] == 1
    assert [item["missing"] for item in body["open"]] == [["集群 余量"]]

    learned = await client.post(
        "/api/cognition/learn",
        headers=auth,
        json={"documents": ["集群 余量 不足", "集群 余量 报警", "集群 余量 检查"]},
    )
    assert learned.status_code == 200

    closed = (await client.get("/api/cognition/knowledge/questions", headers=auth)).json()
    assert closed["stats"]["open"] == 0
    assert closed["stats"]["resolved"] == 1
    assert closed["resolved"][0]["resolved_by"]
    # The rules that asked the question are replayed once the gap is filled.
    assert closed["resolved"][0]["reproduced"] is True

    # The reproduced conclusion is stored as knowledge, not just reported.
    knowledge = (await client.get("/api/cognition/knowledge", headers=auth)).json()
    derived = [
        atom
        for atom in knowledge["atoms"]
        if atom["kind"] == "derived" and atom["statement"] == "需要 扩容"
    ]
    assert derived


async def test_cognition_learned_rules_reach_reasoning(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    learned = await client.post(
        "/api/cognition/learn",
        headers=auth,
        json={
            "documents": ["如果 磁盘 满 那么 写入 失败", "如果 磁盘 满 那么 写入 失败。"]
        },
    )
    assert learned.status_code == 200

    rules = (await client.get("/api/cognition/knowledge/rules", headers=auth)).json()
    assert rules["stats"]["usable"] == 1
    assert rules["rules"][0]["conclusion"] == "写入 失败"

    # Induced rules are opt-in: the same facts derive nothing until asked.
    without = await client.post(
        "/api/cognition/think",
        headers=auth,
        json={"task": "排查 写入", "facts": ["磁盘 满"], "goal": "写入 失败"},
    )
    assert without.json()["chain"]["complete"] is False

    with_rules = await client.post(
        "/api/cognition/think",
        headers=auth,
        json={
            "task": "排查 写入",
            "facts": ["磁盘 满"],
            "goal": "写入 失败",
            "use_learned_rules": True,
        },
    )
    assert with_rules.json()["chain"]["complete"] is True


async def test_cognition_fusion_learns_modality_trust(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    response = await client.post(
        "/api/cognition/think",
        headers=auth,
        json={
            "task": "判断监控是否一致",
            "percepts": [
                {
                    "id": "p1",
                    "modality": "text",
                    "content": "服务器 内存 使用率 98%",
                    "created_at": 1700000000,
                },
                {
                    "id": "p2",
                    "modality": "image",
                    "content": "监控截图：服务器 内存 使用率 62%",
                    "created_at": 1699990000,
                },
            ],
        },
    )
    assert response.status_code == 200
    assert response.json()["context"]["conflicts"][0]["stale"] is True

    trust = (await client.get("/api/cognition/fusion/trust", headers=auth)).json()
    assert trust["stats"]["adjusted"] == 1
    assert trust["stats"]["factors"]["image"] == 0.9
    assert trust["effective"]["image"] == 0.72
    assert trust["effective"]["text"] == 1.0


async def test_cognition_memory_reinforce_credits_episodes(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    first = (
        await client.post(
            "/api/cognition/remember",
            headers=auth,
            json={"task": "部署 服务 失败 排查", "outcome": "旧方案", "lessons": ["旧经验"]},
        )
    ).json()
    await client.post(
        "/api/cognition/remember",
        headers=auth,
        json={"task": "部署 服务 失败 排查", "outcome": "新方案", "lessons": ["新经验"]},
    )

    response = await client.post(
        "/api/cognition/memory/reinforce",
        headers=auth,
        json={"episode_ids": [first["id"]]},
    )
    assert response.status_code == 200
    reinforced = response.json()["reinforced"]
    assert [item["id"] for item in reinforced] == [first["id"]]
    assert reinforced[0]["uses"] == 1

    episodes = (await client.get("/api/cognition/memory", headers=auth)).json()["episodes"]
    stored = {item["id"]: item for item in episodes}
    assert stored[first["id"]]["uses"] == 1


async def test_cognition_think_remembers_and_reuses_a_conclusion(
    env_with_main_agent: Any,
) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    rules = [
        {"id": "r1", "premises": ["磁盘 满"], "conclusion": "磁盘 异常"},
        {"id": "r2", "premises": ["磁盘 异常"], "conclusion": "需要 清理"},
    ]
    first = await client.post(
        "/api/cognition/think",
        headers=auth,
        json={
            "task": "排查 磁盘 问题",
            "facts": ["磁盘 满"],
            "rules": rules,
            "goal": "磁盘 异常",
        },
    )
    assert first.status_code == 200
    assert first.json()["derived"]

    # An inference is not an observation: by default it is not a premise.
    blind = await client.post(
        "/api/cognition/think",
        headers=auth,
        json={"task": "磁盘 异常 时 是否 需要 清理", "rules": rules, "goal": "需要 清理"},
    )
    assert blind.json()["chain"]["complete"] is False

    aware = await client.post(
        "/api/cognition/think",
        headers=auth,
        json={
            "task": "磁盘 异常 时 是否 需要 清理",
            "rules": rules,
            "goal": "需要 清理",
            "use_derived": True,
        },
    )
    body = aware.json()
    assert body["chain"]["complete"] is True
    assert body["justification"]["derived"] == ["磁盘 异常"]


async def test_cognition_think_reasons_over_cross_modal_conflicts(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    response = await client.post(
        "/api/cognition/think",
        headers=auth,
        json={
            "task": "核对监控与文本是否一致",
            "percepts": [
                {"id": "p1", "modality": "text", "content": "服务器 内存 使用率 98%"},
                {"id": "p2", "modality": "image", "content": "监控截图：服务器 内存 使用率 62%"},
            ],
            "rules": [
                {
                    "id": "r1",
                    "premises": ["「使用率」在 text 与 image 上数值不一致"],
                    "conclusion": "需要 人工 核实",
                }
            ],
            "goal": "需要 人工 核实",
        },
    )
    assert response.status_code == 200
    body = response.json()
    assert body["context"]["conflicts"][0]["entity"] == "使用率"
    assert body["context"]["conflicts"][0]["left_value"] == 98.0
    # The disagreement becomes a premise, so the rule fires without the caller
    # restating it.
    assert body["chain"]["complete"] is True
    assert body["chain"]["steps"][0]["rule_id"] == "r1"


async def test_cognition_think_reports_contradictions(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    response = await client.post(
        "/api/cognition/think",
        headers=auth,
        json={
            "task": "扩容 判断",
            "facts": ["服务器 内存 高"],
            "rules": [
                {"id": "r1", "premises": ["服务器 内存 高"], "conclusion": "需要 扩容"},
                {"id": "r2", "premises": ["服务器 内存 高"], "conclusion": "不需要 扩容"},
            ],
            "goal": "需要 扩容",
        },
    )
    assert response.status_code == 200
    body = response.json()
    # Both conclusions are derived; the conflict must be surfaced, not resolved
    # silently by whichever rule fired first.
    assert body["chain"]["contradictions"] == [["不需要 扩容", "需要 扩容"]]
    assert any("自相矛盾" in warning for warning in body["warnings"])


async def test_cognition_think_uses_learned_knowledge(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    learned = await client.post(
        "/api/cognition/learn",
        headers=auth,
        json={"documents": ["部署 失败 重试 日志", "部署 失败 回滚 日志"]},
    )
    assert learned.status_code == 200

    atoms = (await client.get("/api/cognition/knowledge?limit=50", headers=auth)).json()["atoms"]
    assert atoms
    statement = atoms[0]["statement"]

    response = await client.post(
        "/api/cognition/think",
        headers=auth,
        json={
            "task": "部署 失败",
            "rules": [{"id": "r1", "premises": [statement], "conclusion": "需要 复盘"}],
            "goal": "需要 复盘",
        },
    )
    assert response.status_code == 200
    body = response.json()
    # The induced statement is a premise, so the rule fires without the caller
    # restating what the system already learned.
    assert body["chain"]["complete"] is True
    assert body["chain"]["steps"][0]["rule_id"] == "r1"


async def test_cognition_think_reports_missing_premises(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    response = await client.post(
        "/api/cognition/think",
        headers=auth,
        json={
            "task": "判断是否需要扩容",
            "facts": ["服务器 内存 高"],
            "rules": [
                {
                    "id": "r1",
                    "premises": ["服务器 内存 高", "阈值 已超"],
                    "conclusion": "需要 扩容",
                }
            ],
            "goal": "需要 扩容",
        },
    )
    assert response.status_code == 200
    body = response.json()
    assert body["chain"]["complete"] is False
    assert body["gaps"][0]["missing"] == ["阈值 已超"]
    assert body["gaps"][0]["rule_id"] == "r1"
    assert any("还缺前提" in warning for warning in body["warnings"])

    planned = await client.post(
        "/api/cognition/plan",
        headers=auth,
        json={
            "task": "扩容",
            "facts": ["服务器 内存 高"],
            "rules": [
                {
                    "id": "r1",
                    "premises": ["服务器 内存 高", "阈值 已超"],
                    "conclusion": "需要 扩容",
                }
            ],
            "goal": "需要 扩容",
        },
    )
    assert planned.status_code == 200
    plan = planned.json()
    assert plan["steps"][0]["id"] == "verify"
    assert "阈值 已超" in plan["steps"][0]["rationale"]
    assert plan["gaps"][0]["missing"] == ["阈值 已超"]


async def test_cognition_think_reasons_over_cross_modal_facts(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    response = await client.post(
        "/api/cognition/think",
        headers=auth,
        json={
            "task": "判断监控是否一致",
            "percepts": [
                {"id": "p1", "modality": "text", "content": "服务器 内存 告警"},
                {"id": "p2", "modality": "image", "content": "监控截图：服务器 内存 98%"},
            ],
            "rules": [
                {
                    "id": "r1",
                    "premises": ["「内存」同时出现在 text 与 image"],
                    "conclusion": "多模态一致",
                }
            ],
            "goal": "多模态一致",
        },
    )
    assert response.status_code == 200
    body = response.json()
    # The fuser derived the premise; the caller never restated the association.
    assert "「内存」同时出现在 text 与 image" in body["context"]["facts"]
    assert body["chain"]["complete"] is True
    assert body["chain"]["steps"][0]["rule_id"] == "r1"


async def test_cognition_causal_explain_chain(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    observations = [
        {"cause": "内存 泄漏", "effect": "服务 重启", "cause_ts": 1, "effect_ts": 2}
        for _ in range(3)
    ] + [
        {"cause": "服务 重启", "effect": "请求 失败", "cause_ts": 2, "effect_ts": 3}
        for _ in range(3)
    ]
    response = await client.post(
        "/api/cognition/causal",
        headers=auth,
        json={
            "observations": observations,
            "cause": "请求 失败",
            "query": "explain",
            "effect": "请求 失败",
        },
    )
    assert response.status_code == 200
    body = response.json()
    path = body["result"]["path"]
    assert path["cause"] == "内存 泄漏"
    assert [step["effect"] for step in path["steps"]] == ["服务 重启", "请求 失败"]
    assert "最强因果链" in path["explanation"]


async def test_cognition_causal_risks(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    observations = [
        {"cause": "工具 shell", "effect": "任务失败", "cause_ts": 1, "effect_ts": 2}
        for _ in range(3)
    ] + [
        {"cause": "工具 read", "effect": "任务成功", "cause_ts": 1, "effect_ts": 2}
        for _ in range(3)
    ]
    response = await client.post(
        "/api/cognition/causal",
        headers=auth,
        json={"observations": observations, "cause": "工具 shell", "query": "risks"},
    )
    assert response.status_code == 200
    risks = response.json()["result"]["risks"]
    assert [item["cause"] for item in risks] == ["工具 shell"]
    assert risks[0]["effect"] == "任务失败"


async def test_cognition_causal_from_journal(env_with_main_agent: Any) -> None:
    client, server, auth, _agent_id = env_with_main_agent
    empty = await client.post(
        "/api/cognition/causal",
        headers=auth,
        json={"cause": "工具 shell", "use_journal": True},
    )
    assert empty.status_code == 200
    assert empty.json()["edges"] == []

    from happyclaw.infra.cognition.causal_journal import CausalJournal, CausalObservation

    CausalJournal(server.paths).record(
        [CausalObservation("工具 shell", "任务失败", 10.0, 20.0) for _ in range(3)]
    )
    filled = await client.post(
        "/api/cognition/causal",
        headers=auth,
        json={"cause": "工具 shell", "use_journal": True},
    )
    assert filled.status_code == 200
    body = filled.json()
    assert body["edges"]
    assert {item["effect"] for item in body["result"]["effects"]} == {"任务失败"}


async def test_cognition_think_uses_journal_rules(env_with_main_agent: Any) -> None:
    client, server, auth, _agent_id = env_with_main_agent
    from happyclaw.infra.cognition.causal_journal import CausalJournal, CausalObservation

    CausalJournal(server.paths).record(
        [CausalObservation("工具 shell", "任务失败", 10.0, 20.0) for _ in range(3)]
    )
    response = await client.post(
        "/api/cognition/think",
        headers=auth,
        json={
            "task": "检查工具",
            "facts": ["工具 shell"],
            "goal": "任务失败",
            "use_causal": True,
        },
    )
    assert response.status_code == 200
    body = response.json()
    assert body["chain"]["complete"] is True
    assert body["chain"]["steps"][0]["rule_id"].startswith("causal-")


async def test_cognition_memory_roundtrip(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    remembered = await client.post(
        "/api/cognition/remember",
        headers=auth,
        json={
            "task": "部署 服务 失败 排查",
            "outcome": "端口被占用",
            "lessons": ["先检查端口占用"],
            "tags": ["deploy"],
            "agent_id": "main",
        },
    )
    assert remembered.status_code == 200
    episode_id = remembered.json()["id"]

    recalled = await client.post(
        "/api/cognition/recall",
        headers=auth,
        json={"query": "部署 新服务 失败", "k": 3},
    )
    assert recalled.status_code == 200
    hits = recalled.json()["hits"]
    assert hits and hits[0]["episode"]["id"] == episode_id
    assert "先检查端口占用" in hits[0]["episode"]["lessons"]


async def test_cognition_learn_and_benchmark(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    learned = await client.post(
        "/api/cognition/learn",
        headers=auth,
        json={
            "documents": [
                "部署 失败 重试 日志",
                "部署 失败 回滚 日志",
            ]
        },
    )
    assert learned.status_code == 200
    delta = learned.json()
    assert delta["added"]

    knowledge = await client.get("/api/cognition/knowledge", headers=auth)
    assert knowledge.status_code == 200
    statements = [atom["statement"] for atom in knowledge.json()["atoms"]]
    assert any("部署 失败" in statement for statement in statements)

    benchmark = await client.post("/api/cognition/benchmark", headers=auth)
    assert benchmark.status_code == 200
    report = benchmark.json()
    assert report["reasoning"]["score"] == 1.0
    assert report["generalization"]["score"] == 1.0
    assert 0.0 < report["overall"] <= 1.0


async def test_cognition_causal_endpoint(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    observations = []
    for _ in range(3):
        observations.append(
            {"cause": "内存 泄漏", "effect": "服务 重启", "cause_ts": 1, "effect_ts": 2}
        )
        observations.append(
            {"cause": "服务 重启", "effect": "请求 失败", "cause_ts": 2, "effect_ts": 3}
        )
    response = await client.post(
        "/api/cognition/causal",
        headers=auth,
        json={
            "observations": observations,
            "cause": "内存 泄漏",
            "query": "intervene",
            "min_support": 2,
        },
    )
    assert response.status_code == 200
    body = response.json()
    assert body["edges"]
    effects = {item["effect"] for item in body["result"]["effects"]}
    assert {"服务 重启", "请求 失败"} <= effects

    counterfactual = await client.post(
        "/api/cognition/causal",
        headers=auth,
        json={
            "observations": observations,
            "cause": "请求 失败",
            "query": "counterfactual",
            "effect": "内存 泄漏",
        },
    )
    assert counterfactual.status_code == 200
    assert counterfactual.json()["result"]["supported"] is False

    necessary = await client.post(
        "/api/cognition/causal",
        headers=auth,
        json={
            "observations": observations,
            "cause": "内存 泄漏",
            "query": "counterfactual",
            "effect": "请求 失败",
        },
    )
    assert necessary.status_code == 200
    detail = necessary.json()["result"]
    assert detail["supported"] is True
    # The only route to the failure runs through the leak.
    assert detail["necessary"] is True
    assert "必要条件" in detail["explanation"]


async def test_cognition_memory_and_benchmark_history(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    await client.post(
        "/api/cognition/remember",
        headers=auth,
        json={"task": "整理 项目 文档", "outcome": "先列大纲", "lessons": ["先列大纲"]},
    )
    memory = await client.get("/api/cognition/memory", headers=auth)
    assert memory.status_code == 200
    tasks = [item["task"] for item in memory.json()["episodes"]]
    assert "整理 项目 文档" in tasks

    await client.post("/api/cognition/benchmark", headers=auth)
    history = await client.get("/api/cognition/benchmarks", headers=auth)
    assert history.status_code == 200
    reports = history.json()["reports"]
    assert reports and reports[0]["reasoning"]["score"] == 1.0


async def test_cognition_benchmark_trend(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    empty = await client.get("/api/cognition/benchmarks/trend", headers=auth)
    assert empty.status_code == 200
    assert empty.json()["trend"] is None

    assert (await client.post("/api/cognition/benchmark", headers=auth)).status_code == 200
    single = await client.get("/api/cognition/benchmarks/trend", headers=auth)
    assert single.json()["trend"] is None

    assert (await client.post("/api/cognition/benchmark", headers=auth)).status_code == 200
    trend = (await client.get("/api/cognition/benchmarks/trend", headers=auth)).json()["trend"]
    assert trend is not None
    assert trend["regressed"] is False
    assert len(trend["dimensions"]) == 3
    assert {item["dimension"] for item in trend["dimensions"]} == {
        "reasoning",
        "generalization",
        "improvement",
    }


async def test_cognition_repeated_lessons_become_knowledge(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    for _ in range(2):
        remembered = await client.post(
            "/api/cognition/remember",
            headers=auth,
            json={
                "task": "部署 服务 失败 排查",
                "outcome": "端口被占用",
                "lessons": ["先检查端口占用"],
            },
        )
        assert remembered.status_code == 200

    knowledge = await client.get("/api/cognition/knowledge", headers=auth)
    lessons = [atom for atom in knowledge.json()["atoms"] if atom["kind"] == "lesson"]
    assert len(lessons) == 1
    assert "先检查端口占用" in lessons[0]["statement"]

    # The promoted lesson is now a premise the plan can ground on.
    planned = await client.post(
        "/api/cognition/plan", headers=auth, json={"task": "部署 新服务 失败"}
    )
    steps = {step["id"]: step for step in planned.json()["steps"]}
    assert "ground" in steps
    assert "先检查端口占用" in steps["ground"]["rationale"]


async def test_cognition_plan_cites_transfer_success_rate(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    for success in (True, False):
        remembered = await client.post(
            "/api/cognition/remember",
            headers=auth,
            json={
                "task": "部署 服务 失败 排查",
                "outcome": "端口被占用" if success else "回滚发布",
                "lessons": ["先检查端口占用"],
                "success": success,
            },
        )
        assert remembered.status_code == 200

    response = await client.post(
        "/api/cognition/plan",
        headers=auth,
        json={"task": "部署 新服务 失败"},
    )
    assert response.status_code == 200
    body = response.json()
    recall = next(step for step in body["steps"] if step["id"] == "recall")
    # Similarity alone would say "this is the same task"; the outcome says it
    # only worked half the time.
    assert "成功率 50%" in recall["rationale"]
    assert body["memory"]["samples"] == 2
    assert body["memory"]["success_rate"] == 0.5


async def test_cognition_plan_endpoint(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    response = await client.post(
        "/api/cognition/plan",
        headers=auth,
        json={
            "task": "判断是否需要扩容",
            "facts": ["服务器 内存 高", "阈值 已超"],
            "rules": [
                {
                    "id": "r1",
                    "premises": ["服务器 内存 高", "阈值 已超"],
                    "conclusion": "需要 扩容",
                }
            ],
            "goal": "需要 扩容",
        },
    )
    assert response.status_code == 200
    body = response.json()
    steps = {step["id"]: step for step in body["steps"]}
    assert "verify" in steps
    assert steps["verify"]["evidence"] == ["r1"]
    assert steps["execute"]["depends_on"][-1] == "verify"
    assert steps["record"]["depends_on"] == ["execute"]


async def test_cognition_plan_cites_cross_modal_associations(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    response = await client.post(
        "/api/cognition/plan",
        headers=auth,
        json={
            "task": "判断监控是否一致",
            "percepts": [
                {"id": "p1", "modality": "text", "content": "服务器 内存 告警"},
                {"id": "p2", "modality": "image", "content": "监控截图：服务器 内存 98%"},
            ],
        },
    )
    assert response.status_code == 200
    steps = {step["id"]: step for step in response.json()["steps"]}
    assert "跨模态关联" in steps["perceive"]["rationale"]
    assert "「内存」同时出现在 text 与 image" in steps["perceive"]["rationale"]


async def test_cognition_plan_flags_a_stale_observation(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    response = await client.post(
        "/api/cognition/plan",
        headers=auth,
        json={
            "task": "判断监控是否一致",
            "percepts": [
                {
                    "id": "p1",
                    "modality": "text",
                    "content": "服务器 内存 使用率 98%",
                    "created_at": 1700000000,
                },
                {
                    "id": "p2",
                    "modality": "image",
                    "content": "监控截图：服务器 内存 使用率 62%",
                    "created_at": 1699990000,
                },
            ],
        },
    )
    assert response.status_code == 200
    steps = {step["id"]: step for step in response.json()["steps"]}
    # The disagreement is explained by time, not escalated as a live fault.
    assert "可能已过期" in steps["perceive"]["rationale"]
    # And the value moved, which is the actionable part.
    assert "从 62 变为 98" in steps["perceive"]["rationale"]


async def test_cognition_plan_cites_journal_risks(env_with_main_agent: Any) -> None:
    client, server, auth, _agent_id = env_with_main_agent
    from happyclaw.infra.cognition.causal_journal import CausalJournal, CausalObservation

    CausalJournal(server.paths).record(
        [CausalObservation("工具 shell", "任务失败", 10.0, 20.0) for _ in range(3)]
    )
    response = await client.post(
        "/api/cognition/plan",
        headers=auth,
        json={"task": "部署 新服务", "use_causal": True},
    )
    assert response.status_code == 200
    steps = {step["id"]: step for step in response.json()["steps"]}
    assert "risk" in steps
    assert "工具 shell" in steps["risk"]["rationale"]
    assert steps["risk"]["evidence"] == ["工具 shell→任务失败"]

    without = await client.post(
        "/api/cognition/plan",
        headers=auth,
        json={"task": "部署 新服务", "use_causal": False},
    )
    assert all(step["id"] != "risk" for step in without.json()["steps"])


async def test_cognition_failed_plan_steps_become_risks(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    await client.post(
        "/api/cognition/remember",
        headers=auth,
        json={
            "task": "部署 服务 失败 排查",
            "outcome": "端口被占用",
            "lessons": ["先检查端口占用"],
        },
    )
    for _ in range(2):
        planned = await client.post(
            "/api/cognition/plan",
            headers=auth,
            json={"task": "部署 服务 失败 排查", "persist": True},
        )
        plan = planned.json()
        await client.post(
            "/api/cognition/plan/track",
            headers=auth,
            json={
                "plan_id": plan["plan_id"],
                "outcomes": [{"step_id": "recall", "status": "failed"}],
            },
        )

    # Two failed attempts are enough for the step to become a known risk.
    planned = await client.post(
        "/api/cognition/plan",
        headers=auth,
        json={"task": "部署 新服务 失败", "use_causal": True},
    )
    steps = {step["id"]: step for step in planned.json()["steps"]}
    assert "risk" in steps
    assert "复用历史经验" in steps["risk"]["rationale"]


async def test_cognition_plan_track_reports_progress(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    planned = await client.post(
        "/api/cognition/plan", headers=auth, json={"task": "部署 新服务 失败"}
    )
    assert planned.status_code == 200
    plan = planned.json()
    steps = plan["steps"]
    assert steps

    tracked = await client.post(
        "/api/cognition/plan/track",
        headers=auth,
        json={
            "task": plan["task"],
            "steps": steps,
            "outcomes": [{"step_id": steps[0]["id"], "status": "done"}],
        },
    )
    assert tracked.status_code == 200
    body = tracked.json()
    assert body["done"] == [steps[0]["id"]]
    assert body["next_step"] == steps[1]["id"]
    assert body["complete"] is False

    finished = await client.post(
        "/api/cognition/plan/track",
        headers=auth,
        json={
            "task": plan["task"],
            "steps": steps,
            "outcomes": [{"step_id": step["id"], "status": "done"} for step in steps],
        },
    )
    assert finished.json()["complete"] is True


async def test_cognition_plan_persists_across_turns(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    planned = await client.post(
        "/api/cognition/plan",
        headers=auth,
        json={"task": "部署 新服务 失败", "persist": True},
    )
    assert planned.status_code == 200
    plan = planned.json()
    plan_id = plan["plan_id"]
    assert plan_id
    first_step = plan["steps"][0]["id"]

    # The next turn only knows the id and what has run so far.
    tracked = await client.post(
        "/api/cognition/plan/track",
        headers=auth,
        json={"plan_id": plan_id, "outcomes": [{"step_id": first_step, "status": "done"}]},
    )
    assert tracked.status_code == 200
    body = tracked.json()
    assert body["plan_id"] == plan_id
    assert body["progress"]["done"] == [first_step]
    assert body["complete"] is False

    listed = await client.get("/api/cognition/plans", headers=auth)
    assert listed.status_code == 200
    rows = listed.json()["plans"]
    assert [row["id"] for row in rows] == [plan_id]
    # Progress is durable, not just returned once.
    assert rows[0]["progress"]["done"] == [first_step]

    detail = await client.get(f"/api/cognition/plans/{plan_id}", headers=auth)
    assert detail.status_code == 200
    assert detail.json()["plan"]["task"] == plan["task"]
    assert (await client.get("/api/cognition/plans/nope", headers=auth)).status_code == 404
    unknown = await client.post(
        "/api/cognition/plan/track",
        headers=auth,
        json={"plan_id": "nope", "outcomes": []},
    )
    assert unknown.status_code == 404

    repaired = await client.post(
        "/api/cognition/plan/replan",
        headers=auth,
        json={
            "plan_id": plan_id,
            "outcomes": [{"step_id": first_step, "status": "failed", "note": "端口占用"}],
        },
    )
    assert repaired.status_code == 200
    repair = repaired.json()
    # The repaired plan continues the same task under the same id.
    assert repair["plan_id"] == plan_id
    assert any(step["id"] == f"recover-{first_step}" for step in repair["plan"]["steps"])
    assert repair["repaired_progress"]["failed"] == []


async def test_cognition_plan_resumes_an_unfinished_plan(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    planned = await client.post(
        "/api/cognition/plan",
        headers=auth,
        json={"task": "部署 服务 失败 排查", "persist": True},
    )
    assert planned.status_code == 200
    plan = planned.json()
    plan_id = plan["plan_id"]
    first_step = plan["steps"][0]["id"]
    tracked = await client.post(
        "/api/cognition/plan/track",
        headers=auth,
        json={"plan_id": plan_id, "outcomes": [{"step_id": first_step, "status": "done"}]},
    )
    assert tracked.status_code == 200

    # The next turn continues the open plan instead of rebuilding it.
    resumed = await client.post(
        "/api/cognition/plan",
        headers=auth,
        json={"task": "部署 新服务 失败"},
    )
    assert resumed.status_code == 200
    body = resumed.json()
    assert body["resumed_from"] == plan_id
    assert body["done"] == [first_step]
    assert all(step["id"] != first_step for step in body["steps"])
    assert "续接未完成计划" in body["warnings"][-1]

    # Opting out rebuilds the plan from scratch.
    fresh = await client.post(
        "/api/cognition/plan",
        headers=auth,
        json={"task": "部署 新服务 失败", "resume": False},
    )
    assert fresh.json()["resumed_from"] == ""


async def test_cognition_plan_reuses_a_finished_procedure(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    await client.post(
        "/api/cognition/remember",
        headers=auth,
        json={
            "task": "部署 服务 失败 排查",
            "outcome": "端口被占用",
            "lessons": ["先检查端口占用"],
        },
    )
    planned = await client.post(
        "/api/cognition/plan",
        headers=auth,
        json={"task": "部署 服务 失败 排查", "persist": True},
    )
    plan = planned.json()
    plan_id = plan["plan_id"]
    tracked = await client.post(
        "/api/cognition/plan/track",
        headers=auth,
        json={
            "plan_id": plan_id,
            "outcomes": [{"step_id": step["id"], "status": "done"} for step in plan["steps"]],
        },
    )
    assert tracked.json()["complete"] is True

    reused = await client.post(
        "/api/cognition/plan", headers=auth, json={"task": "部署 新服务 失败"}
    )
    steps = {step["id"]: step for step in reused.json()["steps"]}
    assert "reuse" in steps
    assert steps["reuse"]["evidence"] == [plan_id]
    assert "复用历史经验" in steps["reuse"]["rationale"]

    opted_out = await client.post(
        "/api/cognition/plan",
        headers=auth,
        json={"task": "部署 新服务 失败", "use_plans": False},
    )
    assert all(step["id"] != "reuse" for step in opted_out.json()["steps"])


async def test_cognition_finished_plan_becomes_an_episode(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    await client.post(
        "/api/cognition/remember",
        headers=auth,
        json={
            "task": "部署 服务 失败 排查",
            "outcome": "端口被占用",
            "lessons": ["先检查端口占用"],
        },
    )
    planned = await client.post(
        "/api/cognition/plan",
        headers=auth,
        json={"task": "部署 服务 失败 排查", "persist": True},
    )
    plan = planned.json()
    plan_id = plan["plan_id"]
    tracked = await client.post(
        "/api/cognition/plan/track",
        headers=auth,
        json={
            "plan_id": plan_id,
            "outcomes": [{"step_id": step["id"], "status": "done"} for step in plan["steps"]],
        },
    )
    assert tracked.json()["complete"] is True

    memory = await client.get("/api/cognition/memory", headers=auth)
    plan_episodes = [item for item in memory.json()["episodes"] if "plan" in item["tags"]]
    assert len(plan_episodes) == 1
    assert plan_episodes[0]["task"] == "部署 服务 失败 排查"
    assert plan_episodes[0]["success"] is True

    # Executing the plan taught the layer: the next similar task recalls it.
    reused = await client.post(
        "/api/cognition/plan", headers=auth, json={"task": "部署 新服务 失败"}
    )
    steps = {step["id"]: step for step in reused.json()["steps"]}
    assert "recall" in steps
    assert "复用历史经验" in steps["recall"]["rationale"]


async def test_cognition_plan_chains_two_finished_procedures(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    for task, lesson in (
        ("部署 服务 失败 排查", "先检查端口占用"),
        ("整理 文档 结构", "先列大纲"),
    ):
        await client.post(
            "/api/cognition/remember",
            headers=auth,
            json={"task": task, "outcome": "完成", "lessons": [lesson]},
        )
        planned = await client.post(
            "/api/cognition/plan",
            headers=auth,
            json={"task": task, "persist": True},
        )
        plan = planned.json()
        await client.post(
            "/api/cognition/plan/track",
            headers=auth,
            json={
                "plan_id": plan["plan_id"],
                "outcomes": [
                    {"step_id": step["id"], "status": "done"} for step in plan["steps"]
                ],
            },
        )

    composed = await client.post(
        "/api/cognition/plan",
        headers=auth,
        json={"task": "部署 服务 失败 排查 并 整理 文档"},
    )
    reuse = [
        step for step in composed.json()["steps"] if step["id"].startswith("reuse")
    ]
    assert [step["id"] for step in reuse] == ["reuse", "reuse-2"]
    # Two different finished plans, one per part of the composed task.
    assert len({step["evidence"][0] for step in reuse}) == 2


async def test_cognition_plan_replan_repairs_failed_steps(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    planned = await client.post(
        "/api/cognition/plan", headers=auth, json={"task": "部署 新服务 失败"}
    )
    assert planned.status_code == 200
    plan = planned.json()
    steps = plan["steps"]

    repaired = await client.post(
        "/api/cognition/plan/replan",
        headers=auth,
        json={
            "task": plan["task"],
            "steps": steps,
            "outcomes": [
                {"step_id": "execute", "status": "failed", "note": "端口被占用"}
            ],
            "lessons": ["先检查端口占用"],
        },
    )
    assert repaired.status_code == 200
    body = repaired.json()
    assert body["added"] == ["recover-execute"]
    assert body["progress"]["failed"] == ["execute"]
    new_steps = {step["id"]: step for step in body["plan"]["steps"]}
    assert "端口被占用" in new_steps["recover-execute"]["rationale"]
    assert "先检查端口占用" in new_steps["recover-execute"]["rationale"]
    assert new_steps["record"]["depends_on"] == ["recover-execute"]


async def test_cognition_autolearn_status_and_consolidate(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent

    status = await client.get("/api/cognition/status", headers=auth)
    assert status.status_code == 200
    assert status.json()["autolearn"]["pending"] == 0
    assert status.json()["feedback"] == []
    # Forgetting follows the benchmark; without a baseline it uses the default.
    assert status.json()["decay_policy"]["max_unseen"] == 3
    # Confidence is only calibrated once outcomes have been observed.
    assert status.json()["calibration"]["samples"] == 0
    assert status.json()["calibration"]["factor"] == 1.0
    # Every built-in module proves itself instead of merely being declared.
    assert status.json()["modules_ok"] is True
    modules = {item["name"]: item for item in status.json()["capabilities"]}
    assert modules["confidence-calibration"]["health"]["ok"] is True
    assert modules["episodic-memory"]["health"]["metrics"]["episodes"] == 0

    # Nothing buffered yet: consolidation is a no-op, not an error.
    consolidated = await client.post("/api/cognition/consolidate", headers=auth)
    assert consolidated.status_code == 200
    body = consolidated.json()
    assert body["delta"] is None
    assert body["pending"] == 0
    assert body["memory"]["count"] == 0


async def test_cognition_consolidate_builds_a_schema(env_with_main_agent: Any) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    for index in range(3):
        remembered = await client.post(
            "/api/cognition/remember",
            headers=auth,
            json={
                "task": "部署 服务 失败 排查",
                "outcome": "端口被占用",
                "lessons": ["先检查端口占用"],
                "success": index < 2,
            },
        )
        assert remembered.status_code == 200

    consolidated = await client.post("/api/cognition/consolidate", headers=auth)
    assert consolidated.status_code == 200
    memory = consolidated.json()["memory"]
    assert memory["count"] == 1
    assert memory["schemas"][0]["samples"] == 3
    assert memory["schemas"][0]["success_rate"] == 0.6667

    status = await client.get("/api/cognition/status", headers=auth)
    assert status.json()["memory"]["schemas"] == 1


async def test_cognition_calibrates_confidence_against_outcomes(
    env_with_main_agent: Any,
) -> None:
    client, _server, auth, _agent_id = env_with_main_agent
    payload = {
        "task": "部署 服务 失败",
        "facts": ["部署 失败"],
        "rules": [{"id": "r1", "premises": ["部署 失败"], "conclusion": "需要 回滚"}],
        "goal": "需要 回滚",
    }
    first = await client.post("/api/cognition/think", headers=auth, json=payload)
    assert first.status_code == 200
    assert first.json()["confidence"] == 1.0

    # Four turns that claim certainty and then fail.
    for _ in range(4):
        await client.post("/api/cognition/think", headers=auth, json=payload)
        remembered = await client.post(
            "/api/cognition/remember",
            headers=auth,
            json={"task": "部署 服务 失败", "outcome": "回滚失败", "success": False},
        )
        assert remembered.status_code == 200

    status = await client.get("/api/cognition/status", headers=auth)
    calibration = status.json()["calibration"]
    assert calibration["samples"] == 4
    assert calibration["bias"] > 0.15
    assert calibration["factor"] == 0.5

    # The next answer is no longer allowed to claim certainty.
    shrunk = await client.post("/api/cognition/think", headers=auth, json=payload)
    assert shrunk.json()["confidence"] == 0.5
