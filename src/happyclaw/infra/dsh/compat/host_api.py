"""Host-side RPC bridge for a DSH bundle's host half.

The Node runner calls back into Python for capabilities it cannot own:
attachments, per-plugin settings, the default model and job registration. This
module answers those calls with real data and stable refusal codes instead of
the previous silent ``{}`` (which made every callback look successful).

Refusals always carry ``ok: false`` plus a ``HOST_*`` code so ``/status`` can
explain the gap; nothing here fabricates a path, a session or a model.
"""

from __future__ import annotations

import base64
import binascii
import hashlib
import json
import logging
import mimetypes
import os
import re
import threading
from collections.abc import Callable, Mapping
from pathlib import Path
from typing import Any

logger = logging.getLogger(__name__)

MAX_ATTACHMENT_BYTES = 16 * 1024 * 1024
_UNSAFE = re.compile(r"[^A-Za-z0-9._-]")
_EXT = re.compile(r"^[.][A-Za-z0-9]{1,8}$")
_MIME_EXT = {
    "image/png": ".png",
    "image/jpeg": ".jpg",
    "image/gif": ".gif",
    "image/webp": ".webp",
    "image/svg+xml": ".svg",
    "application/json": ".json",
    "text/plain": ".txt",
}

ToolRecorder = Callable[[Mapping[str, Any]], None]
PromptRecorder = Callable[[Mapping[str, Any]], None]


def happyclaw_home() -> Path:
    raw = os.environ.get("HAPPYCLAW_HOME", "").strip()
    return Path(raw).expanduser() if raw else Path.home() / ".happyclaw"


def native_id(plugin_id: str) -> str:
    base = plugin_id.split(":", 1)[1] if ":" in plugin_id else plugin_id
    return _UNSAFE.sub("-", base).lstrip("._-") or "plugin"


def plugin_data_dir(plugin_id: str) -> Path:
    path = happyclaw_home() / "plugin-data" / "dsh" / native_id(plugin_id)
    path.mkdir(parents=True, exist_ok=True)
    return path


def _decode_data(value: str) -> tuple[bytes, str | None]:
    text = value.strip()
    if text.startswith("data:"):
        header, _, payload = text.partition(",")
        mime = header[5:].split(";", 1)[0].strip() or None
        return base64.b64decode(payload, validate=False), mime
    return base64.b64decode(text, validate=False), None


class HostBridge:
    """Answer runner-initiated RPC with real host data or a stable refusal."""

    def __init__(
        self,
        plugin_id: str,
        *,
        record_tool: ToolRecorder | None = None,
        record_prompt: PromptRecorder | None = None,
    ) -> None:
        self.plugin_id = plugin_id
        self.root = plugin_data_dir(plugin_id)
        self._record_tool = record_tool
        self._record_prompt = record_prompt
        self._lock = threading.Lock()

    # -- entry point -------------------------------------------------------
    def handle(self, method: str, params: Mapping[str, Any] | None) -> Any:
        data = dict(params or {})
        try:
            return self._dispatch(method, data)
        except Exception as exc:  # pragma: no cover - defensive
            logger.debug("host bridge failed for %s/%s", self.plugin_id, method, exc_info=True)
            return {"ok": False, "code": "HOST_API_THROW", "message": f"{type(exc).__name__}: {exc}"}

    def _dispatch(self, method: str, params: dict[str, Any]) -> Any:
        if method in ("attachments.saveImage", "attachments.add", "attachments.upload"):
            return self._save_attachment(params)
        if method == "attachments.readImage":
            return self._read_attachment(params)
        if method == "settings.get":
            return self._settings_get(params)
        if method == "settings.set":
            return self._settings_set(params)
        if method == "agents.defaultModel":
            return os.environ.get("HAPPYCLAW_DSH_DEFAULT_MODEL") or None
        if method in ("tools.register", "prompt.section"):
            return self._record(method, params)
        if method.startswith(("sessions.", "agents.", "subagents.")):
            domain = method.split(".", 1)[0].upper()
            return {"ok": False, "code": f"HOST_{domain}_UNSUPPORTED", "method": method}
        if method == "directory.pick":
            return {"ok": False, "code": "HOST_DIRECTORY_PICKER_UNSUPPORTED"}
        if method.startswith("jobs."):
            return {"ok": False, "code": "HOST_JOBS_UNSUPPORTED", "method": method}
        return {"ok": False, "code": "HOST_API_UNSUPPORTED", "method": method}

    # -- attachments -------------------------------------------------------
    def _attachments_dir(self) -> Path:
        path = self.root / "attachments"
        path.mkdir(parents=True, exist_ok=True)
        return path

    def _save_attachment(self, params: dict[str, Any]) -> dict[str, Any]:
        nested = params.get("input") if isinstance(params.get("input"), Mapping) else {}
        raw_value = params.get("data") or params.get("base64") or nested.get("data") or nested.get("base64")
        if not raw_value:
            return {"ok": False, "code": "HOST_ATTACHMENT_NO_DATA"}
        try:
            blob, mime = _decode_data(str(raw_value))
        except (binascii.Error, ValueError):
            return {"ok": False, "code": "HOST_ATTACHMENT_BAD_BASE64"}
        if len(blob) > MAX_ATTACHMENT_BYTES:
            return {"ok": False, "code": "HOST_ATTACHMENT_TOO_LARGE", "limit": MAX_ATTACHMENT_BYTES}
        media_type = str(params.get("mediaType") or nested.get("mediaType") or mime or "").strip()
        filename = str(params.get("filename") or nested.get("filename") or "").strip()
        suffix = Path(filename).suffix.lower() if filename else ""
        if not _EXT.match(suffix):
            suffix = _MIME_EXT.get(media_type) or mimetypes.guess_extension(media_type or "") or ".bin"
        name = f"{hashlib.sha256(blob).hexdigest()[:16]}{suffix}"
        target = self._attachments_dir() / name
        if not target.is_file():
            target.write_bytes(blob)
        return {
            "ok": True,
            "path": str(target),
            "filename": filename or name,
            "name": name,
            "media_type": media_type or mimetypes.guess_type(name)[0] or "application/octet-stream",
            "size": len(blob),
            "url": f"/api/dsh-compat/plugin-data/{native_id(self.plugin_id)}/attachments/{name}",
        }

    def _read_attachment(self, params: dict[str, Any]) -> dict[str, Any]:
        ref = str(params.get("ref") or params.get("path") or "").strip()
        if not ref:
            return {"ok": False, "code": "HOST_ATTACHMENT_NOT_FOUND"}
        if "/attachments/" in ref:
            ref = ref.rsplit("/attachments/", 1)[1].split("?", 1)[0]
        candidate = Path(ref)
        if not candidate.is_absolute():
            candidate = self._attachments_dir() / candidate.name
        try:
            resolved = candidate.resolve()
            resolved.relative_to(self._attachments_dir().resolve())
        except (OSError, ValueError):
            return {"ok": False, "code": "HOST_ATTACHMENT_NOT_FOUND"}
        if not resolved.is_file():
            return {"ok": False, "code": "HOST_ATTACHMENT_NOT_FOUND"}
        mime = mimetypes.guess_type(resolved.name)[0] or "application/octet-stream"
        encoded = base64.b64encode(resolved.read_bytes()).decode("ascii")
        return {
            "ok": True,
            "path": str(resolved),
            "media_type": mime,
            "dataUrl": f"data:{mime};base64,{encoded}",
        }

    # -- settings ----------------------------------------------------------
    def _settings_path(self) -> Path:
        return self.root / "settings.json"

    def _load_settings(self) -> dict[str, Any]:
        try:
            value = json.loads(self._settings_path().read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError):
            return {}
        return value if isinstance(value, dict) else {}

    def _settings_get(self, params: dict[str, Any]) -> Any:
        key = params.get("key")
        values = self._load_settings()
        if key is None:
            return values
        return values.get(str(key))

    def _settings_set(self, params: dict[str, Any]) -> dict[str, Any]:
        key = params.get("key")
        if key is None:
            return {"ok": False, "code": "HOST_SETTINGS_KEY_REQUIRED"}
        with self._lock:
            values = self._load_settings()
            values[str(key)] = params.get("value")
            temp = self._settings_path().with_suffix(".json.tmp")
            temp.write_text(json.dumps(values, ensure_ascii=False, indent=2), encoding="utf-8")
            temp.replace(self._settings_path())
        return {"ok": True, "key": str(key), "value": values[str(key)]}

    # -- publication -------------------------------------------------------
    def _record(self, method: str, params: dict[str, Any]) -> dict[str, Any]:
        if method == "tools.register" and self._record_tool is not None:
            self._record_tool(params)
        elif method == "prompt.section" and self._record_prompt is not None:
            self._record_prompt(params)
        return {"ok": True}


def build_host_handler(
    plugin_id: str,
    *,
    record_tool: ToolRecorder | None = None,
    record_prompt: PromptRecorder | None = None,
    scheduler: Any | None = None,
) -> Callable[[str, Mapping[str, Any]], Any]:
    """Return the ``on_host_request`` callable for one plugin's runner."""

    bridge = HostBridge(plugin_id, record_tool=record_tool, record_prompt=record_prompt)

    def handler(method: str, params: Mapping[str, Any] | None) -> Any:
        if scheduler is not None and method.startswith("jobs."):
            handled = scheduler.handle(method, params or {})
            if handled is not None:
                return handled
        return bridge.handle(method, params)

    return handler


__all__ = [
    "HostBridge",
    "build_host_handler",
    "native_id",
    "happyclaw_home",
    "plugin_data_dir",
]
