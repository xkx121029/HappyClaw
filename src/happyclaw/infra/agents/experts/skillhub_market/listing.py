"""SkillHub skillset listing: paginated fetch with single-flight TTL cache."""

from __future__ import annotations

import logging
import threading
import time
from urllib.parse import quote

from happyclaw.infra.agents.experts.skillhub_market.errors import (
    SkillHubMarketError,
    SkillHubMarketErrorKind,
    validate_skillset_slug,
)
from happyclaw.infra.agents.experts.skillhub_market.http import (
    _HTTP_TIMEOUT,
    _api_url,
    _http_json_get,
)
from happyclaw.infra.agents.experts.skillhub_market.models import (
    SkillHubSkillset,
    _coerce_positive_int,
    _skillset_from_raw,
)
from happyclaw.infra.agents.experts.skillhub_market.scenes import _ordered_scenes

logger = logging.getLogger(__name__)

_SKILLSET_PAGE_SIZE = 100
_MAX_SKILLSET_PAGES = 20
_SKILLSET_LIST_CACHE_TTL_SECONDS = 300.0

_skillset_list_cache: list[SkillHubSkillset] | None = None
_skillset_list_cache_at: float = 0.0
_skillset_list_lock = threading.Lock()
_skillset_list_cv = threading.Condition(_skillset_list_lock)
_skillset_list_loading = False


def fetch_skillsets(query: str = "", *, scene: str = "") -> list[SkillHubSkillset]:
    items, _scenes = browse_skillsets(query, scene=scene)
    return items


def list_skillset_scenes() -> list[str]:
    """Return distinct SkillHub scenes in product nav order."""
    _items, scenes = browse_skillsets()
    return scenes


def browse_skillsets(
    query: str = "",
    *,
    scene: str = "",
) -> tuple[list[SkillHubSkillset], list[str]]:
    """Fetch skillsets once and return ``(filtered_items, all_scenes)``."""
    all_items = _fetch_all_skillsets()
    present = {item.scene.strip() for item in all_items if item.scene.strip()}
    scenes = _ordered_scenes(present)

    items = all_items
    scene_key = scene.strip().lower()
    if scene_key:
        items = [item for item in items if item.scene.lower() == scene_key]
    q = query.strip().lower()
    if q:
        items = [
            item
            for item in items
            if q in item.slug.lower()
            or q in item.display_name.lower()
            or q in item.display_name_en.lower()
            or q in item.summary.lower()
            or q in item.summary_en.lower()
            or q in item.scene.lower()
            or q in item.sub_scene.lower()
        ]
    return items, scenes


def _fetch_all_skillsets(*, force: bool = False) -> list[SkillHubSkillset]:
    """Fetch the full SkillHub skillset list.

    The SkillHub endpoint defaults to 20 rows even though it returns ``total``.
    ``limit=`` is ignored by the current API; ``page`` + ``pageSize`` is the
    supported shape. Results are cached in-process for a short TTL with
    single-flight refresh and stale fallback on upstream failure.
    """
    global _skillset_list_cache, _skillset_list_cache_at, _skillset_list_loading

    with _skillset_list_cv:
        now = time.monotonic()
        if (
            not force
            and _skillset_list_cache is not None
            and (now - _skillset_list_cache_at) < _SKILLSET_LIST_CACHE_TTL_SECONDS
        ):
            return list(_skillset_list_cache)

        while _skillset_list_loading:
            _skillset_list_cv.wait(timeout=_HTTP_TIMEOUT + 5)
            now = time.monotonic()
            if (
                not force
                and _skillset_list_cache is not None
                and (now - _skillset_list_cache_at) < _SKILLSET_LIST_CACHE_TTL_SECONDS
            ):
                return list(_skillset_list_cache)

        stale = list(_skillset_list_cache) if _skillset_list_cache is not None else None
        _skillset_list_loading = True

    try:
        items = _load_all_skillsets_uncached()
        with _skillset_list_cv:
            _skillset_list_cache = items
            _skillset_list_cache_at = time.monotonic()
            return list(items)
    except SkillHubMarketError:
        if stale is not None and not force:
            logger.warning("SkillHub skillset list refresh failed; serving stale cache")
            return stale
        raise
    finally:
        with _skillset_list_cv:
            _skillset_list_loading = False
            _skillset_list_cv.notify_all()


def _load_all_skillsets_uncached() -> list[SkillHubSkillset]:
    items: list[SkillHubSkillset] = []
    seen: set[str] = set()
    total: int | None = None
    page = 1

    while page <= _MAX_SKILLSET_PAGES:
        data = _http_json_get(
            _api_url(
                "/api/v1/skillsets",
                params={"page": page, "pageSize": _SKILLSET_PAGE_SIZE},
            )
        )
        raw_items = data.get("skillSets") if isinstance(data, dict) else None
        if not isinstance(raw_items, list):
            raise SkillHubMarketError(
                "SkillHub skillsets response is invalid",
                kind=SkillHubMarketErrorKind.UPSTREAM_BAD_PAYLOAD,
            )
        if total is None:
            total = _coerce_positive_int(data.get("total")) if isinstance(data, dict) else None

        page_items = [_skillset_from_raw(x) for x in raw_items if isinstance(x, dict)]
        for item in page_items:
            if not item.slug or item.slug in seen:
                continue
            seen.add(item.slug)
            items.append(item)

        if not raw_items:
            break
        if total is not None and len(items) >= total:
            break
        if len(raw_items) < _SKILLSET_PAGE_SIZE:
            break
        page += 1

    return items


def fetch_skillset(slug: str) -> SkillHubSkillset:
    safe_slug = validate_skillset_slug(slug)
    data = _http_json_get(_api_url(f"/api/v1/skillsets/{quote(safe_slug, safe='')}"))
    if not isinstance(data, dict):
        raise SkillHubMarketError(
            f"SkillHub skillset {safe_slug!r} not found",
            kind=SkillHubMarketErrorKind.NOT_FOUND,
        )
    item = _skillset_from_raw(data)
    if not item.slug:
        raise SkillHubMarketError(
            f"SkillHub skillset {safe_slug!r} not found",
            kind=SkillHubMarketErrorKind.NOT_FOUND,
        )
    return item
