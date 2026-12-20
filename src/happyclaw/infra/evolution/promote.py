"""Stage and promote a built artifact into a versioned install.

Linux switches a ``current`` symlink atomically. Windows writes a
``launcher.json`` pointer plus ``pending.json``; the supervisor performs the
actual restart, so promotion never tries to replace a running executable.
"""

from __future__ import annotations

import json
import os
import shutil
import sys
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

from happyclaw.infra.evolution.artifact import inspect_artifact
from happyclaw.infra.evolution.storage import JsonStore
from happyclaw.infra.evolution.targets import evolution_root
from happyclaw.infra.utils.paths import PathLayout


class Promoter:
    def __init__(
        self,
        *,
        paths: PathLayout,
        guard: Any = None,
        clock: Callable[[], float] = time.time,
        platform: str | None = None,
    ) -> None:
        self._paths = paths
        self._guard = guard
        self._clock = clock
        self._platform = platform or sys.platform
        self._store = JsonStore(evolution_root(paths))
        self._root = evolution_root(paths) / "versions"

    # -- queries ----------------------------------------------------------

    def versions(self) -> list[dict[str, Any]]:
        if not self._root.is_dir():
            return []
        current = self.current()
        items: list[dict[str, Any]] = []
        for entry in sorted(self._root.iterdir()):
            if not entry.is_dir():
                continue
            manifest = self._read_manifest(entry)
            if manifest is None:
                continue
            manifest["current"] = manifest.get("version") == current
            items.append(manifest)
        items.sort(key=lambda item: int(item.get("staged_at") or 0), reverse=True)
        return items

    def current(self) -> str | None:
        if self._is_windows():
            payload = self._store.read("versions/launcher.json")
            if isinstance(payload, dict):
                value = payload.get("current")
                return str(value) if value else None
            return None
        link = self._root / "current"
        if link.is_symlink():
            return link.resolve().name
        return None

    # -- mutations --------------------------------------------------------

    def stage(self, artifact: Path, *, version: str, job_id: str) -> dict[str, Any]:
        version = (version or "").strip()
        if not version:
            raise ValueError("version is required")
        target = self._root / version
        target.mkdir(parents=True, exist_ok=True)
        destination = target / artifact.name
        shutil.copy2(artifact, destination)
        info = inspect_artifact(destination)
        manifest = {
            "version": version,
            "job_id": job_id,
            "name": info["name"],
            "size": info["size"],
            "sha256": info["sha256"],
            "staged_at": int(self._clock()),
        }
        (target / "manifest.json").write_text(
            json.dumps(manifest, ensure_ascii=False, indent=2), encoding="utf-8"
        )
        return manifest

    def promote(self, version: str) -> dict[str, Any]:
        target = self._root / version
        if not target.is_dir():
            raise FileNotFoundError(f"version {version} is not staged")
        previous = self.current()
        if self._is_windows():
            self._write_launcher(version, previous)
            self._store.write(
                "versions/pending.json",
                {"version": version, "requested_at": int(self._clock())},
            )
        else:
            self._switch_symlink(target)
        if self._guard is not None:
            attempt = self._guard.begin(
                target_version=version, channel="self", auto=True
            )
            self._guard.finish(attempt.id, success=True)
        return {
            "version": version,
            "previous": previous,
            "restart_required": True,
            "platform": self._platform,
        }

    def rollback(self, version: str | None = None) -> dict[str, Any]:
        """Roll back to ``version`` when given, otherwise to the previous one."""
        if self._is_windows():
            payload = self._store.read("versions/launcher.json")
            data = payload if isinstance(payload, dict) else {}
            current = str(data.get("current") or "")
            target = (version or "").strip() or str(data.get("previous") or "")
            if not target:
                raise FileNotFoundError("no previous version")
            if not (self._root / target).is_dir():
                raise FileNotFoundError(f"version {target} is not staged")
            self._write_launcher(target, current)
            return {
                "version": target,
                "previous": current,
                "restart_required": True,
                "platform": self._platform,
            }
        current_version = self.current()
        if version and version.strip():
            target_version = version.strip()
            if not (self._root / target_version).is_dir():
                raise FileNotFoundError(f"version {target_version} is not staged")
        else:
            candidates = [
                item
                for item in self.versions()
                if item.get("version") and item.get("version") != current_version
            ]
            if not candidates:
                raise FileNotFoundError("no previous version")
            target_version = str(candidates[0]["version"])
        self._switch_symlink(self._root / target_version)
        return {
            "version": target_version,
            "previous": current_version,
            "restart_required": True,
            "platform": self._platform,
        }

    # -- internals --------------------------------------------------------

    def _is_windows(self) -> bool:
        return self._platform.startswith("win")

    def _read_manifest(self, directory: Path) -> dict[str, Any] | None:
        path = directory / "manifest.json"
        try:
            payload = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, TypeError, ValueError):
            return None
        return payload if isinstance(payload, dict) else None

    def _write_launcher(self, current: str, previous: str | None) -> None:
        self._store.write(
            "versions/launcher.json",
            {
                "current": current,
                "previous": previous or "",
                "updated_at": int(self._clock()),
            },
        )

    def _switch_symlink(self, target: Path) -> None:
        self._root.mkdir(parents=True, exist_ok=True)
        link = self._root / "current"
        tmp = self._root / ".current.tmp"
        if tmp.is_symlink() or tmp.exists():
            tmp.unlink()
        os.symlink(target.name, tmp, target_is_directory=True)
        os.replace(tmp, link)


__all__ = ["Promoter"]
