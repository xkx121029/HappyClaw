"""Turn conversation messages into multimodal percepts.

The gateway stores LangChain wire messages as JSON. This module projects their
content blocks (text, image, audio, video, file) into :class:`Percept` objects so
the fusion layer can reason over what the user actually sent, not only over the
text the model happened to quote.
"""

from __future__ import annotations

import json
from typing import Any
from urllib.parse import unquote, urlparse

from happyclaw.infra.cognition.schema import Modality, Percept
from happyclaw.infra.utils.ulid import new_ulid

_MAX_TEXT_CHARS = 2000

_TEXT_TYPES = frozenset({"text", "input_text", "output_text"})
_IMAGE_TYPES = frozenset({"image_url", "image", "input_image"})
_AUDIO_TYPES = frozenset({"input_audio", "audio", "audio_url"})
_VIDEO_TYPES = frozenset({"video", "video_url", "input_video"})
_FILE_TYPES = frozenset({"file", "document", "input_file"})


def _basename(url: str) -> str:
    try:
        name = unquote(urlparse(url).path.rsplit("/", 1)[-1])
    except ValueError:
        return ""
    return name.strip()


def _clip(text: str) -> str:
    cleaned = " ".join((text or "").split())
    if len(cleaned) <= _MAX_TEXT_CHARS:
        return cleaned
    return cleaned[:_MAX_TEXT_CHARS].rstrip() + "…"


def _percept(
    *,
    modality: Modality,
    content: str,
    percept_id: str,
    role: str,
    block_type: str,
    uri: str = "",
    metadata: dict[str, Any] | None = None,
) -> Percept | None:
    text = _clip(content)
    if not text:
        return None
    payload = {"role": role, "block_type": block_type}
    if metadata:
        payload.update(metadata)
    return Percept(
        id=percept_id,
        modality=modality,
        content=text,
        uri=uri,
        metadata=payload,
    )


def _from_block(
    block: Any,
    *,
    message_id: str,
    role: str,
    index: int,
) -> Percept | None:
    percept_id = f"{message_id}:{index}" if message_id else new_ulid()
    if isinstance(block, str):
        return _percept(
            modality=Modality.TEXT,
            content=block,
            percept_id=percept_id,
            role=role,
            block_type="text",
        )
    if not isinstance(block, dict):
        return None
    block_type = str(block.get("type") or "").lower()
    if block_type in _TEXT_TYPES or (not block_type and isinstance(block.get("text"), str)):
        return _percept(
            modality=Modality.TEXT,
            content=str(block.get("text") or ""),
            percept_id=percept_id,
            role=role,
            block_type="text",
        )
    if block_type in _IMAGE_TYPES:
        raw = block.get("image_url")
        url = raw.get("url") if isinstance(raw, dict) else raw
        url = str(url or block.get("url") or "")
        caption = str(block.get("alt") or block.get("caption") or "").strip()
        if not caption and not url:
            return None
        return _percept(
            modality=Modality.IMAGE,
            content=caption or _basename(url) or "图片",
            percept_id=percept_id,
            role=role,
            block_type="image",
            uri=url,
            metadata={"has_caption": bool(caption)},
        )
    if block_type in _AUDIO_TYPES:
        raw = block.get("input_audio")
        url = raw.get("url") if isinstance(raw, dict) else raw
        url = str(url or block.get("url") or "")
        transcript = str(block.get("transcript") or block.get("text") or "").strip()
        if not transcript and not url:
            return None
        return _percept(
            modality=Modality.AUDIO,
            content=transcript or _basename(url) or "音频",
            percept_id=percept_id,
            role=role,
            block_type="audio",
            uri=url,
            metadata={"has_transcript": bool(transcript)},
        )
    if block_type in _VIDEO_TYPES:
        raw = block.get("video_url")
        url = raw.get("url") if isinstance(raw, dict) else raw
        url = str(url or block.get("url") or "")
        caption = str(block.get("caption") or "").strip()
        if not caption and not url:
            return None
        return _percept(
            modality=Modality.VIDEO,
            content=caption or _basename(url) or "视频",
            percept_id=percept_id,
            role=role,
            block_type="video",
            uri=url,
        )
    if block_type in _FILE_TYPES:
        raw = block.get("file")
        name = raw.get("filename") if isinstance(raw, dict) else None
        name = str(name or block.get("filename") or block.get("name") or "")
        url = str(block.get("url") or "")
        if not name and not url:
            return None
        return _percept(
            modality=Modality.FILE,
            content=name or _basename(url) or "文件",
            percept_id=percept_id,
            role=role,
            block_type="file",
            uri=url,
        )
    text = block.get("text")
    if isinstance(text, str) and text.strip():
        return _percept(
            modality=Modality.TEXT,
            content=text,
            percept_id=percept_id,
            role=role,
            block_type=block_type or "text",
        )
    return None


def percepts_from_content(
    content: Any,
    *,
    message_id: str = "",
    role: str = "",
) -> list[Percept]:
    """Project one message's content (string or block list) into percepts."""
    blocks = content if isinstance(content, list) else [content]
    percepts: list[Percept] = []
    for index, block in enumerate(blocks):
        percept = _from_block(block, message_id=message_id, role=role, index=index)
        if percept is not None:
            percepts.append(percept)
    return percepts


def percepts_from_message_json(raw: str, *, message_id: str = "") -> list[Percept]:
    """Project a stored wire message into percepts; bad JSON yields nothing."""
    try:
        payload = json.loads(raw)
    except (TypeError, ValueError):
        return []
    if not isinstance(payload, dict):
        return []
    role = str(payload.get("role") or payload.get("type") or "")
    content = payload.get("content")
    if content is None and isinstance(payload.get("data"), dict):
        content = payload["data"].get("content")
    if content is None:
        return []
    return percepts_from_content(content, message_id=message_id, role=role)


__all__ = ["percepts_from_content", "percepts_from_message_json"]
