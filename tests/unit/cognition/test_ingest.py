"""Ingestion: conversation content blocks become multimodal percepts."""

from __future__ import annotations

import json

from happyclaw.infra.cognition.ingest import (
    percepts_from_content,
    percepts_from_message_json,
)
from happyclaw.infra.cognition.schema import Modality


def test_text_content_becomes_one_percept() -> None:
    percepts = percepts_from_content("部署 失败 重试", message_id="m1", role="user")
    assert len(percepts) == 1
    assert percepts[0].modality is Modality.TEXT
    assert percepts[0].id == "m1:0"
    assert percepts[0].metadata["role"] == "user"


def test_block_list_maps_every_modality() -> None:
    content = [
        {"type": "text", "text": "服务器 内存 告警"},
        {"type": "image_url", "image_url": {"url": "http://x/mem.png"}, "alt": "内存 监控 截图"},
        {"type": "input_audio", "input_audio": {"url": "http://x/a.mp3"}, "transcript": "需要 扩容"},
        {"type": "video_url", "video_url": {"url": "http://x/v.mp4"}, "caption": "机房 巡检"},
        {"type": "file", "file": {"filename": "report.pdf"}},
    ]
    percepts = percepts_from_content(content, message_id="m2", role="user")
    assert [item.modality for item in percepts] == [
        Modality.TEXT,
        Modality.IMAGE,
        Modality.AUDIO,
        Modality.VIDEO,
        Modality.FILE,
    ]
    assert percepts[1].content == "内存 监控 截图"
    assert percepts[1].uri == "http://x/mem.png"
    assert percepts[2].content == "需要 扩容"
    assert percepts[4].content == "report.pdf"


def test_image_without_caption_falls_back_to_filename() -> None:
    percepts = percepts_from_content(
        [{"type": "image_url", "image_url": {"url": "http://x/%E6%88%AA%E5%9B%BE.png"}}],
        message_id="m3",
    )
    assert percepts[0].content == "截图.png"
    assert percepts[0].metadata["has_caption"] is False


def test_message_json_roundtrip_and_bad_input() -> None:
    raw = json.dumps({"role": "user", "content": [{"type": "text", "text": "你好"}]})
    percepts = percepts_from_message_json(raw, message_id="m4")
    assert len(percepts) == 1
    assert percepts[0].content == "你好"

    assert percepts_from_message_json("not-json", message_id="m5") == []
    assert percepts_from_message_json(json.dumps({"role": "user"}), message_id="m6") == []


def test_empty_blocks_are_skipped() -> None:
    percepts = percepts_from_content(
        [{"type": "text", "text": "   "}, {"type": "image_url", "image_url": {"url": ""}}],
        message_id="m7",
    )
    assert percepts == []
