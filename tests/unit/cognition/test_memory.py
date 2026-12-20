"""Memory: durable episodes, hybrid recall and cross-task transfer."""

from __future__ import annotations

from happyclaw.infra.cognition.memory import CognitiveMemory, Episode
from happyclaw.infra.utils.paths import PathLayout


def _memory(tmp_path) -> CognitiveMemory:
    return CognitiveMemory(PathLayout(tmp_path / "home"), clock=lambda: 1000)


def test_consolidate_folds_near_duplicate_episodes(tmp_path) -> None:
    memory = _memory(tmp_path)
    for index in range(4):
        memory.remember(
            task="部署 服务 失败 排查",
            outcome="端口被占用",
            lessons=("先检查端口占用",),
            success=index < 3,
        )
    result = memory.consolidate()
    assert len(result.schemas) == 1
    schema = result.schemas[0]
    assert schema.samples == 4
    assert schema.success_rate == 0.75
    assert schema.lessons == ("先检查端口占用",)
    assert memory.stats()["schemas"] == 1


def test_consolidate_leaves_singletons_alone(tmp_path) -> None:
    memory = _memory(tmp_path)
    memory.remember(task="安排 本周 日程", outcome="固定会议优先", lessons=("先排固定会议",))
    result = memory.consolidate()
    assert result.schemas == ()
    assert result.merged == 0
    assert memory.stats()["schemas"] == 0


def test_consolidate_orders_lessons_by_recurrence(tmp_path) -> None:
    memory = _memory(tmp_path)
    memory.remember(task="部署 服务 失败 排查", outcome="a", lessons=("偶尔", "常见"))
    memory.remember(task="部署 服务 失败 排查", outcome="b", lessons=("常见",))
    memory.remember(task="部署 服务 失败 排查", outcome="c", lessons=("常见",))
    schema = memory.consolidate().schemas[0]
    assert schema.lessons == ("常见", "偶尔")


def test_transfer_prefers_the_schema_over_top_k_episodes(tmp_path) -> None:
    memory = _memory(tmp_path)
    for index in range(6):
        memory.remember(
            task="部署 服务 失败 排查",
            outcome="端口被占用",
            lessons=("先检查端口占用",),
            success=index < 4,
        )
    memory.consolidate()
    plan = memory.transfer("部署 新服务 失败", k=3)
    # The schema aggregates all six episodes, not just the three recall returned.
    assert plan.samples == 6
    assert abs(plan.success_rate - 4 / 6) < 1e-3
    assert "先检查端口占用" in plan.lessons


def test_remember_and_recall(tmp_path) -> None:
    memory = _memory(tmp_path)
    deploy = memory.remember(
        task="部署 服务 失败 排查",
        outcome="端口被占用",
        lessons=("先检查端口占用",),
        tags=("deploy",),
    )
    memory.remember(task="安排 本周 日程", outcome="固定会议优先", lessons=("先排固定会议",))

    hits = memory.recall("部署 新服务 失败", k=3)
    assert hits
    assert hits[0].episode.id == deploy.id
    assert hits[0].score > 0.1

    assert memory.stats()["episodes"] == 2
    assert memory.stats()["with_lessons"] == 2


def test_recall_prefers_the_recent_episode_when_similarity_ties(tmp_path) -> None:
    now = {"value": 1_000_000.0}
    memory = CognitiveMemory(PathLayout(tmp_path / "home"), clock=lambda: now["value"])
    memory.remember(
        task="部署 服务 失败 排查", outcome="旧方案", lessons=("旧经验",)
    )
    now["value"] += 60 * 24 * 3600  # two half-lives later
    memory.remember(
        task="部署 服务 失败 排查", outcome="新方案", lessons=("新经验",)
    )

    hits = memory.recall("部署 服务 失败 排查", k=2)
    assert len(hits) == 2
    # Same task text means identical similarity — recency decides the order.
    assert hits[0].episode.lessons == ("新经验",)
    assert abs(hits[0].recency - 1.0) < 1e-9
    assert abs(hits[1].recency - 0.25) < 1e-6
    assert hits[0].score > hits[1].score


def test_recall_reports_recency_for_old_episodes(tmp_path) -> None:
    memory = _memory(tmp_path)
    memory.remember(task="整理 文档 结构", outcome="先列大纲", lessons=("先列大纲",))
    hit = memory.recall("整理 文档 结构")[0]
    # Episodes written at the same clock tick are fully fresh.
    assert hit.recency == 1.0
    assert "recency" in hit.to_dict()


def test_reinforce_raises_salience_and_persists(tmp_path) -> None:
    paths = PathLayout(tmp_path / "home")
    memory = CognitiveMemory(paths, clock=lambda: 1000)
    first = memory.remember(task="部署 服务 失败 排查", outcome="旧方案", lessons=("旧经验",))
    memory.remember(task="部署 服务 失败 排查", outcome="新方案", lessons=("新经验",))

    updated = memory.reinforce(first.id)
    assert updated is not None
    assert updated.uses == 1
    assert updated.last_used_at == 1000
    assert memory.stats()["reinforced"] == 1

    hits = memory.recall("部署 服务 失败 排查", k=2)
    assert hits[0].episode.id == first.id
    # A fresh instance reads the reinforced record back from the index.
    reloaded = CognitiveMemory(paths, clock=lambda: 1000)
    assert reloaded.list_episodes()[0].uses == 1


def test_reinforce_unknown_episode_is_ignored(tmp_path) -> None:
    memory = _memory(tmp_path)
    assert memory.reinforce("missing") is None
    assert memory.reinforce("") is None


def test_salience_is_bounded(tmp_path) -> None:
    memory = _memory(tmp_path)
    first = memory.remember(task="整理 文档 结构", outcome="a", lessons=("先列大纲",))
    memory.remember(task="整理 文档 结构", outcome="b", lessons=("先列大纲",))
    for _ in range(20):
        memory.reinforce(first.id)

    hits = memory.recall("整理 文档 结构", k=2)
    scores = {hit.episode.id: hit.score for hit in hits}
    # Saturated salience adds at most the salience weight (0.05).
    assert scores[first.id] - min(scores.values()) <= 0.05 + 1e-9


def test_episode_roundtrip() -> None:
    episode = Episode(
        id="e1",
        task="t",
        outcome="o",
        lessons=("l1",),
        tags=("a",),
        success=False,
        embedding=(0.5, 0.5),
        created_at=1,
    )
    restored = Episode.from_dict(episode.to_dict())
    assert restored == episode


def test_transfer_collects_lessons_only_from_similar_tasks(tmp_path) -> None:
    memory = _memory(tmp_path)
    memory.remember(
        task="部署 服务 失败 排查",
        outcome="端口被占用",
        lessons=("先检查端口占用", "再回滚发布"),
    )
    memory.remember(
        task="预算 审批 超时",
        outcome="审批链路过长",
        lessons=("先走加急审批",),
    )

    plan = memory.transfer("部署 新服务 失败")
    assert "先检查端口占用" in plan.lessons
    assert "先走加急审批" not in plan.lessons
    assert plan.confidence > 0
    assert plan.sources

    empty = memory.transfer("一个完全无关的任务：天文观测")
    assert "先走加急审批" not in empty.lessons


def test_transfer_reports_the_outcome_success_rate(tmp_path) -> None:
    memory = _memory(tmp_path)
    memory.remember(
        task="部署 服务 失败 排查",
        outcome="端口被占用",
        lessons=("先检查端口占用",),
        success=True,
    )
    memory.remember(
        task="部署 服务 失败 排查",
        outcome="回滚发布",
        lessons=("先回滚发布",),
        success=False,
    )

    plan = memory.transfer("部署 新服务 失败")
    assert plan.samples == 2
    assert abs(plan.success_rate - 0.5) < 1e-9
    assert plan.to_dict()["samples"] == 2
    assert plan.to_dict()["success_rate"] == 0.5


def test_transfer_without_history_reports_no_samples(tmp_path) -> None:
    plan = _memory(tmp_path).transfer("部署 新服务 失败")
    assert plan.samples == 0
    assert plan.success_rate == 0.0


def test_index_is_appended_and_used_for_listing(tmp_path) -> None:
    memory = _memory(tmp_path)
    episode = memory.remember(task="部署 服务 失败 排查", outcome="端口被占用")
    index = tmp_path / "home" / "cognition" / "memory" / "index.jsonl"
    assert index.is_file()
    assert episode.id in index.read_text(encoding="utf-8")

    # Listing must come from the index, not from re-reading every episode file.
    (tmp_path / "home" / "cognition" / "memory" / f"{episode.id}.json").unlink()
    listed = memory.list_episodes()
    assert [item.id for item in listed] == [episode.id]


def test_index_rebuilds_from_legacy_episode_files(tmp_path) -> None:
    memory = _memory(tmp_path)
    episode = memory.remember(task="整理 项目 文档", outcome="先列大纲")
    index = tmp_path / "home" / "cognition" / "memory" / "index.jsonl"
    index.unlink()

    # A store written before the index existed still lists its episodes.
    assert [item.id for item in memory.list_episodes()] == [episode.id]
    assert index.is_file()


def test_index_skips_corrupt_lines(tmp_path) -> None:
    memory = _memory(tmp_path)
    episode = memory.remember(task="安排 本周 日程", outcome="固定会议优先")
    index = tmp_path / "home" / "cognition" / "memory" / "index.jsonl"
    with index.open("a", encoding="utf-8") as handle:
        handle.write("{not json}\n")

    assert [item.id for item in memory.list_episodes()] == [episode.id]
