"""Reading plugin.yaml: UI surfaces, icon, group and version."""

from __future__ import annotations

import logging
import os
import re
from pathlib import Path
from typing import Any

import yaml

from happyclaw.infra.agents.plugins.constants import (
    PLUGIN_UI_INVOKE_DEFAULT_TIMEOUT_SECONDS,
    PLUGIN_UI_INVOKE_MAX_TIMEOUT_SECONDS,
    PLUGIN_UI_INVOKE_MAX_TOOLS,
    PLUGIN_UI_INVOKE_MIN_TIMEOUT_SECONDS,
    PLUGIN_UI_MAX_PAGES,
    PLUGIN_UI_NAV_NO_PAGES,
    PLUGIN_UI_PAGE_ID_PATTERN,
    PLUGIN_UI_PAGE_REASON_DUPLICATE,
    PLUGIN_UI_PAGE_REASON_ID,
    PLUGIN_UI_PAGE_REASON_PATH,
    PLUGIN_UI_SLOTS,
    PLUGIN_UI_SURFACE_REASON_DUPLICATE,
    PLUGIN_UI_SURFACE_REASON_SLOT,
)

logger = logging.getLogger(__name__)


_ICON_FILE_SUFFIXES = {".svg", ".png", ".jpg", ".jpeg", ".webp", ".gif"}

_MARKET_ASSET_SUFFIXES = frozenset({".svg", ".png", ".jpg", ".jpeg", ".webp", ".gif"})

PLUGIN_GROUPS: frozenset[str] = frozenset(
    {
        "lifestyle",
        "news",
        "finance",
        "media",
        "fun",
        "games",
        "tools",
        "ops",
    },
)


def _read_plugin_yaml(plugin_dir: Path) -> dict[str, Any]:
    raw = yaml.safe_load((plugin_dir / "plugin.yaml").read_text(encoding="utf-8"))
    return raw if isinstance(raw, dict) else {}


def parse_plugin_ui_meta(plugin_dir: Path) -> dict[str, Any] | None:
    """Return ``{entry, manifest, surfaces, pages, nav, invoke}`` for ``ui``.

    Missing entry file → ``None`` (treat as backend-only). Harness ignores the
    ``ui`` key; HappyClaw surfaces it for Dashboard dynamic loading.

    ``surfaces`` is additive: legacy plugins that only declare ``entry`` keep
    working, and a bad slot is reported instead of silently mounting nowhere.
    ``pages``/``nav``/``invoke`` are the v1.1 sidebar-section contract; they are
    ignored unless ``entry`` exists.
    """
    try:
        data = _read_plugin_yaml(plugin_dir)
    except Exception:
        return None
    ui = data.get("ui")
    if not isinstance(ui, dict):
        return None
    entry = str(ui.get("entry") or "ui/dist/index.js").strip()
    manifest = str(ui.get("manifest") or "ui/dist/manifest.json").strip()
    if not entry or ".." in entry.replace("\\", "/").split("/"):
        return None
    if ".." in manifest.replace("\\", "/").split("/"):
        return None
    if not (plugin_dir / entry).is_file():
        logger.warning(
            "plugin %s declares ui.entry=%s but file is missing",
            plugin_dir.name,
            entry,
        )
        return None
    plugin_id = str(data.get("id") or plugin_dir.name).strip() or plugin_dir.name
    pages = _parse_ui_pages(ui.get("pages"))
    return {
        "entry": entry,
        "manifest": manifest,
        "surfaces": _parse_ui_surfaces(ui.get("surfaces")),
        "pages": pages,
        "nav": _parse_ui_nav(ui.get("nav"), plugin_dir, plugin_id, pages),
        "invoke": _parse_ui_invoke(ui.get("invoke")),
    }


def _parse_ui_title(raw: Any, fallback: str) -> tuple[str, dict[str, str]]:
    """Localized title → (default text, per-locale map).

    ``zh`` wins as the default because the product's primary locale is Chinese;
    the Dashboard picks ``titles[locale]`` when present.
    """
    if isinstance(raw, dict):
        titles = {
            str(key).strip().lower(): str(value).strip()
            for key, value in raw.items()
            if str(value).strip()
        }
        if not titles:
            return fallback, {}
        text = titles.get("zh") or titles.get("en") or next(iter(titles.values()))
        return text, titles
    text = str(raw or "").strip()
    return (text or fallback), {}


def _parse_ui_pages(raw: Any) -> list[dict[str, Any]]:
    """Normalize ``ui.pages``; never raises, always reports a reason code."""
    if not isinstance(raw, list):
        return []
    out: list[dict[str, Any]] = []
    seen: set[str] = set()
    for item in raw:
        if len(out) >= PLUGIN_UI_MAX_PAGES:
            break
        if not isinstance(item, dict):
            continue
        page_id = str(item.get("id") or "").strip()
        title, titles = _parse_ui_title(item.get("title"), page_id)
        path = str(item.get("path") or page_id).strip()
        reason_code = None
        if not page_id or re.fullmatch(PLUGIN_UI_PAGE_ID_PATTERN, page_id) is None:
            reason_code = PLUGIN_UI_PAGE_REASON_ID
        elif page_id in seen:
            reason_code = PLUGIN_UI_PAGE_REASON_DUPLICATE
        elif re.fullmatch(PLUGIN_UI_PAGE_ID_PATTERN, path) is None:
            reason_code = PLUGIN_UI_PAGE_REASON_PATH
        if reason_code is None:
            seen.add(page_id)
        out.append(
            {
                "id": page_id,
                "path": path,
                "title": title,
                "titles": titles,
                "supported": reason_code is None,
                "reason_code": reason_code,
            }
        )
    return out


def _parse_ui_nav(
    raw: Any,
    plugin_dir: Path,
    plugin_id: str,
    pages: list[dict[str, Any]],
) -> dict[str, Any] | None:
    """Sidebar section for the plugin's pages; ignored when no page is usable."""
    if not isinstance(raw, dict):
        return None
    usable = [page for page in pages if page.get("supported")]
    if not usable:
        return {"reason_code": PLUGIN_UI_NAV_NO_PAGES, "supported": False}
    nav_id = str(raw.get("id") or plugin_id).strip()
    if re.fullmatch(PLUGIN_UI_PAGE_ID_PATTERN, nav_id) is None:
        nav_id = plugin_id
    title, titles = _parse_ui_title(raw.get("title"), nav_id)
    raw_order = raw.get("order")
    order = 1000
    if raw_order is not None:
        try:
            order = int(raw_order)
        except (TypeError, ValueError):
            order = 1000
    icon = _resolve_relative_asset(plugin_dir, plugin_id, raw.get("icon"))
    return {
        "id": nav_id,
        "title": title,
        "titles": titles,
        "icon": icon,
        "order": max(0, min(order, 10000)),
        "supported": True,
        "reason_code": None,
    }


def _parse_ui_invoke(raw: Any) -> dict[str, Any]:
    """Tool allow-list the plugin's pages may call through the host."""
    tools: list[str] = []
    timeout = PLUGIN_UI_INVOKE_DEFAULT_TIMEOUT_SECONDS
    if isinstance(raw, dict):
        declared = raw.get("tools")
        if isinstance(declared, list):
            for entry in declared:
                name = str(entry).strip()
                if name and name not in tools:
                    tools.append(name)
                if len(tools) >= PLUGIN_UI_INVOKE_MAX_TOOLS:
                    break
        raw_timeout = raw.get("timeout_seconds")
        if raw_timeout is not None:
            try:
                timeout = float(raw_timeout)
            except (TypeError, ValueError):
                timeout = PLUGIN_UI_INVOKE_DEFAULT_TIMEOUT_SECONDS
    timeout = max(
        PLUGIN_UI_INVOKE_MIN_TIMEOUT_SECONDS,
        min(timeout, PLUGIN_UI_INVOKE_MAX_TIMEOUT_SECONDS),
    )
    return {"tools": tools, "timeout_seconds": timeout}


def _resolve_relative_asset(
    plugin_dir: Path,
    plugin_id: str,
    raw: Any,
) -> str | None:
    """Resolve a plugin-relative image path to ``/api/plugins/{id}/ui/...``."""
    if raw is None:
        return None
    icon = str(raw).strip()
    if not icon or len(icon) > 2048:
        return None
    if icon.startswith(("http://", "https://", "/api/", "data:image/")) or icon.startswith("//"):
        return icon
    cleaned = icon.lstrip("/").replace("\\", "/")
    if (
        not cleaned
        or ".." in cleaned.split("/")
        or Path(cleaned).suffix.lower() not in _ICON_FILE_SUFFIXES
    ):
        return icon
    target = (plugin_dir / cleaned).resolve()
    try:
        target.relative_to(plugin_dir.resolve())
    except ValueError:
        return icon
    if target.is_file():
        return f"/api/plugins/{plugin_id}/ui/{cleaned}"
    return icon


def _parse_ui_surfaces(raw: Any) -> list[dict[str, Any]]:
    """Normalize the declarative surface list; never raises."""
    if not isinstance(raw, list):
        return []
    out: list[dict[str, Any]] = []
    seen: set[str] = set()
    for item in raw:
        if not isinstance(item, dict):
            continue
        surface_id = str(item.get("id") or "").strip()
        if not surface_id or re.fullmatch(r"[A-Za-z0-9._-]+", surface_id) is None:
            continue
        slot = str(item.get("slot") or "").strip()
        title = str(item.get("title") or "").strip() or surface_id
        duplicate = surface_id in seen
        if not duplicate:
            seen.add(surface_id)
        supported = slot in PLUGIN_UI_SLOTS and not duplicate
        reason_code = None
        if duplicate:
            reason_code = PLUGIN_UI_SURFACE_REASON_DUPLICATE
        elif slot not in PLUGIN_UI_SLOTS:
            reason_code = PLUGIN_UI_SURFACE_REASON_SLOT
        out.append(
            {
                "id": surface_id,
                "slot": slot,
                "title": title,
                "supported": supported,
                "reason_code": reason_code,
            }
        )
    return out


def parse_plugin_group(plugin_dir: Path) -> str | None:
    """Optional ``group`` slug from ``plugin.yaml`` (e.g. ``lifestyle``, ``games``)."""
    try:
        data = _read_plugin_yaml(plugin_dir)
    except Exception:
        return None
    raw = data.get("group")
    if raw is None:
        return None
    group = str(raw).strip().lower().replace("_", "-")
    if not group or len(group) > 64:
        return None
    if not all(ch.isalnum() or ch == "-" for ch in group):
        return None
    return group


def parse_plugin_icon(
    plugin_dir: Path,
    *,
    asset_prefix: str | None = None,
) -> str | None:
    """Optional ``icon`` from ``plugin.yaml`` for Dashboard cards.

    Accepts emoji text, absolute ``http(s)://`` / ``/api/...`` URLs, or a
    plugin-relative image path (e.g. ``icon.svg``) resolved to
    ``/api/plugins/{id}/ui/...`` (or ``asset_prefix`` when listing the market).
    """
    try:
        data = _read_plugin_yaml(plugin_dir)
    except Exception:
        return None
    raw = data.get("icon")
    if raw is None:
        return None
    icon = str(raw).strip()
    if not icon or len(icon) > 2048:
        return None
    if icon.startswith(("http://", "https://", "/api/", "data:image/")) or icon.startswith("//"):
        return icon
    # Relative image file shipped with the plugin package.
    cleaned = icon.lstrip("/").replace("\\", "/")
    if (
        cleaned
        and ".." not in cleaned.split("/")
        and Path(cleaned).suffix.lower() in _ICON_FILE_SUFFIXES
    ):
        target = (plugin_dir / cleaned).resolve()
        try:
            target.relative_to(plugin_dir.resolve())
        except ValueError:
            return icon
        if target.is_file():
            plugin_id = str(data.get("id") or plugin_dir.name).strip() or plugin_dir.name
            prefix = (asset_prefix or f"/api/plugins/{plugin_id}/ui").rstrip("/")
            return f"{prefix}/{cleaned}"
    return icon


def parse_plugin_requires(plugin_dir: Path) -> list[str]:
    try:
        data = _read_plugin_yaml(plugin_dir)
    except Exception:
        return []
    raw = data.get("requires") or []
    if not isinstance(raw, list):
        return []
    return [str(r).strip() for r in raw if str(r).strip()]


def _read_installed_version(plugin_dir: Path) -> str | None:
    try:
        data = _read_plugin_yaml(plugin_dir)
    except Exception:
        return None
    ver = data.get("version")
    if ver is None:
        return None
    text = str(ver).strip()
    return text or None


def _read_tree(root: Path) -> list[tuple[str, bytes]]:
    payloads: list[tuple[str, bytes]] = []
    if not root.is_dir():
        return payloads
    for dirpath, _dirnames, filenames in os.walk(root):
        current = Path(dirpath)
        for filename in filenames:
            path = current / filename
            try:
                if path.is_symlink() or not path.is_file():
                    continue
                payloads.append((path.relative_to(root).as_posix(), path.read_bytes()))
            except OSError:
                continue
    return payloads


def _version_tuple(version: str | None) -> tuple[int, ...]:
    ver = str(version or "0").strip() or "0"
    parts: list[int] = []
    for bit in ver.split("."):
        try:
            parts.append(int(bit))
        except ValueError:
            parts.append(0)
    return tuple(parts) or (0,)
