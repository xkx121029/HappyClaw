"""Fusion: unified context, coverage, confidence and cross-modal links."""

from __future__ import annotations

from happyclaw.infra.cognition.fusion import MultimodalFuser
from happyclaw.infra.cognition.schema import Modality, Percept


def _percept(percept_id: str, modality: Modality, content: str, confidence: float = 1.0) -> Percept:
    return Percept(id=percept_id, modality=modality, content=content, confidence=confidence)


def test_fuse_text_and_image_shares_entities() -> None:
    context = MultimodalFuser().fuse(
        [
            _percept("p1", Modality.TEXT, "服务器 内存 告警 需要 扩容"),
            _percept("p2", Modality.IMAGE, "监控截图：服务器 内存 使用率 98%"),
        ]
    )
    assert context.coverage == {"text": 1, "image": 1}
    assert "[text]" in context.text and "[image]" in context.text
    assert len(context.embedding) == 64
    assert 0.0 < context.confidence <= 1.0
    assert context.links
    assert context.links[0].kind == "shared_entity"
    assert context.links[0].weight >= 0.25
    assert "服务器" in context.links[0].shared


def test_cross_modal_links_become_reasoning_facts() -> None:
    context = MultimodalFuser().fuse(
        [
            _percept("p1", Modality.TEXT, "服务器 内存 告警"),
            _percept("p2", Modality.IMAGE, "监控截图：服务器 内存 98%"),
        ]
    )
    assert "「内存」同时出现在 text 与 image" in context.facts
    assert context.to_dict()["facts"] == list(context.facts)


def test_same_modality_never_links() -> None:
    context = MultimodalFuser().fuse(
        [
            _percept("p1", Modality.TEXT, "服务器 内存 告警"),
            _percept("p2", Modality.TEXT, "服务器 内存 98%"),
        ]
    )
    assert context.links == ()
    assert context.facts == ()


def test_fuse_deduplicates_and_handles_empty() -> None:
    fuser = MultimodalFuser()
    context = fuser.fuse(
        [
            _percept("p1", Modality.TEXT, "same words"),
            _percept("p2", Modality.TEXT, "same words"),
        ]
    )
    assert context.coverage == {"text": 1}

    empty = fuser.fuse([])
    assert empty.text == ""
    assert empty.embedding == ()
    assert empty.confidence == 0.0


def test_audio_transcript_carries_lower_reliability() -> None:
    context = MultimodalFuser().fuse(
        [
            _percept("p1", Modality.TEXT, "预算 审批 超时", 0.9),
            _percept("p2", Modality.AUDIO, "预算 审批 超时", 0.6),
        ]
    )
    assert context.coverage == {"text": 1, "audio": 1}
    assert context.confidence < 0.9


def test_conflicting_measurements_become_a_premise() -> None:
    context = MultimodalFuser().fuse(
        [
            _percept("p1", Modality.TEXT, "服务器 内存 使用率 98%"),
            _percept("p2", Modality.IMAGE, "监控截图：服务器 内存 使用率 62%"),
        ]
    )
    assert len(context.conflicts) == 1
    conflict = context.conflicts[0]
    assert conflict.entity == "使用率"
    assert (conflict.left_value, conflict.right_value) == (98.0, 62.0)
    assert conflict.left_modality == "text"
    assert conflict.right_modality == "image"
    assert "98" in conflict.detail and "62" in conflict.detail
    assert "「使用率」在 text 与 image 上数值不一致" in context.facts
    assert context.to_dict()["conflicts"][0]["entity"] == "使用率"


def test_agreeing_measurements_become_a_link_and_a_premise() -> None:
    context = MultimodalFuser().fuse(
        [
            _percept("p1", Modality.TEXT, "服务器 内存 使用率 98%"),
            _percept("p2", Modality.IMAGE, "监控截图：服务器 内存 使用率 98%"),
        ]
    )
    assert context.conflicts == ()
    agreement = [link for link in context.links if link.kind == "shared_measurement"]
    assert agreement
    assert agreement[0].shared == ("使用率",)
    assert "「使用率」在 text 与 image 上数值一致" in context.facts
    assert any(
        link["kind"] == "shared_measurement" for link in context.to_dict()["links"]
    )


def test_agreement_survives_a_wording_difference() -> None:
    context = MultimodalFuser().fuse(
        [
            _percept("p1", Modality.TEXT, "服务器 内存 使用率 98%"),
            _percept("p2", Modality.IMAGE, "服务器 内存 使用率 98"),
        ]
    )
    assert "「使用率」在 text 与 image 上数值一致" in context.facts


def test_same_modality_never_agrees() -> None:
    context = MultimodalFuser().fuse(
        [
            _percept("p1", Modality.TEXT, "服务器 内存 使用率 98%"),
            _percept("p2", Modality.TEXT, "服务器 内存 使用率 98%"),
        ]
    )
    assert context.links == ()
    assert not any("数值一致" in fact for fact in context.facts)


def test_close_measurements_are_not_a_conflict() -> None:
    context = MultimodalFuser().fuse(
        [
            _percept("p1", Modality.TEXT, "服务器 内存 使用率 98%"),
            _percept("p2", Modality.IMAGE, "监控截图：服务器 内存 使用率 97%"),
        ]
    )
    assert context.conflicts == ()
    assert not any("不一致" in fact for fact in context.facts)
    # Within tolerance is agreement, not a conflict.
    assert any("数值一致" in fact for fact in context.facts)


def test_conflicts_lower_the_fused_confidence() -> None:
    agreed = MultimodalFuser().fuse(
        [
            _percept("p1", Modality.TEXT, "服务器 内存 使用率 98%"),
            _percept("p2", Modality.IMAGE, "监控截图：服务器 内存 使用率 98%"),
        ]
    )
    disagreed = MultimodalFuser().fuse(
        [
            _percept("p1", Modality.TEXT, "服务器 内存 使用率 98%"),
            _percept("p2", Modality.IMAGE, "监控截图：服务器 内存 使用率 62%"),
        ]
    )
    assert agreed.conflicts == ()
    assert disagreed.confidence < agreed.confidence


def test_same_modality_never_conflicts() -> None:
    context = MultimodalFuser().fuse(
        [
            _percept("p1", Modality.TEXT, "服务器 内存 使用率 98%"),
            _percept("p2", Modality.TEXT, "服务器 内存 使用率 62%"),
        ]
    )
    assert context.conflicts == ()


def _timed(percept_id: str, modality: Modality, content: str, created_at: int) -> Percept:
    return Percept(
        id=percept_id, modality=modality, content=content, created_at=created_at
    )


def test_stale_observation_explains_a_conflict() -> None:
    context = MultimodalFuser().fuse(
        [
            _timed("p1", Modality.TEXT, "服务器 内存 使用率 98%", 1_700_000_000),
            _timed("p2", Modality.IMAGE, "监控截图：服务器 内存 使用率 62%", 1_699_990_000),
        ]
    )
    conflict = context.conflicts[0]
    assert conflict.stale is True
    assert conflict.stale_id == "p2"
    assert conflict.stale_seconds == 10_000
    assert "可能已过期" in conflict.detail
    # A second premise lets a rule prefer the newer reading.
    assert "「使用率」的 image 观测已过期" in context.facts
    assert context.to_dict()["conflicts"][0]["stale"] is True


def test_recent_observations_are_a_live_conflict() -> None:
    context = MultimodalFuser().fuse(
        [
            _timed("p1", Modality.TEXT, "服务器 内存 使用率 98%", 1_700_000_000),
            _timed("p2", Modality.IMAGE, "监控截图：服务器 内存 使用率 62%", 1_700_000_060),
        ]
    )
    conflict = context.conflicts[0]
    assert conflict.stale is False
    assert conflict.stale_id == ""
    assert not any("已过期" in fact for fact in context.facts)


def test_stale_conflict_costs_less_confidence_than_a_live_one() -> None:
    live = MultimodalFuser().fuse(
        [
            _timed("p1", Modality.TEXT, "服务器 内存 使用率 98%", 1_700_000_000),
            _timed("p2", Modality.IMAGE, "监控截图：服务器 内存 使用率 62%", 1_700_000_060),
        ]
    )
    stale = MultimodalFuser().fuse(
        [
            _timed("p1", Modality.TEXT, "服务器 内存 使用率 98%", 1_700_000_000),
            _timed("p2", Modality.IMAGE, "监控截图：服务器 内存 使用率 62%", 1_699_990_000),
        ]
    )
    assert stale.confidence > live.confidence


def test_missing_timestamps_are_not_stale() -> None:
    context = MultimodalFuser().fuse(
        [
            _percept("p1", Modality.TEXT, "服务器 内存 使用率 98%"),
            _percept("p2", Modality.IMAGE, "监控截图：服务器 内存 使用率 62%"),
        ]
    )
    assert context.conflicts[0].stale is False


def test_timed_disagreement_becomes_a_trend() -> None:
    context = MultimodalFuser().fuse(
        [
            _timed("p1", Modality.TEXT, "服务器 内存 使用率 98%", 1_700_000_000),
            _timed("p2", Modality.IMAGE, "监控截图：服务器 内存 使用率 62%", 1_699_990_000),
        ]
    )
    assert len(context.trends) == 1
    trend = context.trends[0]
    assert trend.entity == "使用率"
    assert (trend.first_value, trend.last_value) == (62.0, 98.0)
    assert trend.direction == "上升"
    assert trend.delta == 36.0
    assert trend.detail == "「使用率」从 62 变为 98（image → text）"
    # The trend is a citable premise, not just a display string.
    assert trend.detail in context.facts
    assert context.to_dict()["trends"][0]["direction"] == "上升"


def test_untimed_disagreement_is_not_a_trend() -> None:
    context = MultimodalFuser().fuse(
        [
            _percept("p1", Modality.TEXT, "服务器 内存 使用率 98%"),
            _percept("p2", Modality.IMAGE, "监控截图：服务器 内存 使用率 62%"),
        ]
    )
    assert context.trends == ()
    assert not any("变为" in fact for fact in context.facts)


def test_same_modality_never_trends() -> None:
    context = MultimodalFuser().fuse(
        [
            _timed("p1", Modality.TEXT, "服务器 内存 使用率 98%", 1_700_000_000),
            _timed("p2", Modality.TEXT, "服务器 内存 使用率 62%", 1_699_990_000),
        ]
    )
    assert context.trends == ()
