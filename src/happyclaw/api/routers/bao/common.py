from __future__ import annotations

import json
import os
from pathlib import PurePosixPath
from typing import Any

from happyclaw.api.routers.bao.constants import (
    _BAO_HEX_RE,
    _BAO_LOOK_RE,
    _REPLY_TEXT,
    DEFAULT_PROJECT_KEY,
)


def _json_object(raw: Any) -> dict[str, Any]:
    if not isinstance(raw, str) or not raw.strip():
        return {}
    try:
        parsed = json.loads(raw)
    except (TypeError, ValueError):
        return {}
    return parsed if isinstance(parsed, dict) else {}


def _look_id(value: Any, fallback: str) -> str:
    """Return a stored engine id, or the default when the value is unusable."""
    if isinstance(value, str) and _BAO_LOOK_RE.match(value):
        return value
    return fallback


def _hex_or_none(value: Any) -> str | None:
    """Stored custom colours may predate validation; keep valid ones only."""
    if isinstance(value, str) and _BAO_HEX_RE.match(value.strip()):
        return value.strip().lower()
    return None


def _reply(code: str, params: dict[str, Any] | None = None) -> dict[str, Any]:
    params = params or {}
    template = _REPLY_TEXT.get(code, "")
    return {
        "reply_code": code,
        "reply_params": params,
        "reply_text": template.format(**params) if params else template,
    }


def _match_any(text_cf: str, markers: tuple[str, ...]) -> bool:
    return any(marker in text_cf for marker in markers)


def _norm_path(value: str) -> str:
    text = str(value or "").replace("\\", "/").rstrip("/")
    # Windows paths are case-insensitive; compare them the same way Chat's
    # workspace grouping does so two agents on the same folder share a project.
    return text.casefold() if os.name == "nt" else text


def project_identity(workspace_dir: str, default_root: str) -> tuple[str, str, bool]:
    """Map a workspace folder to ``(key, name, is_default)``.

    Agents whose workspace lives under ``{HAPPYCLAW_HOME}/agents`` (the create-time
    default) are grouped into the default project, mirroring the dashboard's
    sidebar grouping. Explicit workspace folders become their own project.
    """
    normalized = _norm_path(workspace_dir)
    root = _norm_path(default_root)
    if not normalized or normalized == root or normalized.startswith(f"{root}/"):
        return DEFAULT_PROJECT_KEY, "", True
    name = PurePosixPath(normalized).name or normalized
    return f"ws:{normalized}", name, False


def _text_matches(text: str, value: str | None) -> bool:
    needle = (value or "").strip().casefold()
    return len(needle) >= 2 and needle in text


def _parse_model_json(text: str) -> dict[str, Any] | None:
    cleaned = text.strip()
    if cleaned.startswith("```"):
        cleaned = cleaned.strip("`")
        if cleaned.lower().startswith("json"):
            cleaned = cleaned[4:]
    start = cleaned.find("{")
    end = cleaned.rfind("}")
    if start < 0 or end <= start:
        return None
    try:
        parsed = json.loads(cleaned[start : end + 1])
    except (TypeError, ValueError):
        return None
    return parsed if isinstance(parsed, dict) else None
