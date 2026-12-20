"""Atomic JSON storage for self-evolution state.

The proposal ledger, code jobs and upgrade attempts are small, single-user
records. Keeping them as JSON files under ``~/.happyclaw/evolution/`` avoids a
schema migration and keeps the control-plane database untouched.

Every write goes through a temporary file plus :func:`os.replace`, so a crash
mid-write can never leave a truncated record. A process-wide lock serialises
read-modify-write cycles inside one server process.
"""

from __future__ import annotations

import json
import os
import threading
from pathlib import Path
from typing import Any

_LOCK = threading.RLock()


class JsonStore:
    """Read and write JSON documents below one root directory."""

    def __init__(self, root: Path) -> None:
        self._root = Path(root)

    @property
    def root(self) -> Path:
        return self._root

    def path(self, relative: str) -> Path:
        """Resolve *relative* below the root, rejecting traversal."""
        candidate = (self._root / relative).resolve()
        root = self._root.resolve()
        if candidate != root and root not in candidate.parents:
            raise ValueError(f"path escapes the evolution root: {relative}")
        return candidate

    def read(self, relative: str, default: Any = None) -> Any:
        path = self.path(relative)
        try:
            raw = path.read_text(encoding="utf-8")
        except FileNotFoundError:
            return default
        except OSError:
            return default
        try:
            return json.loads(raw)
        except (TypeError, ValueError):
            return default

    def write(self, relative: str, payload: Any) -> Path:
        path = self.path(relative)
        path.parent.mkdir(parents=True, exist_ok=True)
        tmp = path.with_name(f".{path.name}.tmp")
        text = json.dumps(payload, ensure_ascii=False, indent=2, sort_keys=False)
        with _LOCK:
            tmp.write_text(text, encoding="utf-8")
            os.replace(tmp, path)
        return path

    def list_documents(self, relative_dir: str) -> list[dict[str, Any]]:
        """Return every ``*.json`` document in *relative_dir*, newest first."""
        directory = self.path(relative_dir)
        if not directory.is_dir():
            return []
        documents: list[dict[str, Any]] = []
        for entry in sorted(directory.glob("*.json")):
            try:
                payload = json.loads(entry.read_text(encoding="utf-8"))
            except (OSError, TypeError, ValueError):
                continue
            if isinstance(payload, dict):
                documents.append(payload)
        documents.sort(key=lambda item: int(item.get("created_at") or 0), reverse=True)
        return documents

    def lock(self) -> threading.RLock:
        return _LOCK


__all__ = ["JsonStore"]
