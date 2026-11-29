"""SkillHub HTTP helpers: size-limited fetch, JSON decode, URL building."""

from __future__ import annotations

import json
from typing import Any
from urllib.error import HTTPError, URLError
from urllib.parse import quote, urlencode
from urllib.request import Request, urlopen

from happyclaw.infra.agents.experts.skillhub_market.errors import (
    SkillHubMarketError,
    SkillHubMarketErrorKind,
)
from happyclaw.infra.skills.skillhub_common import (
    HTTP_READ_CHUNK,
    MAX_HTTP_BYTES,
    skillset_origin,
)
from happyclaw.infra.utils.ssl_errors import looks_like_ssl_error

_HTTP_TIMEOUT = 30
_MAX_HTTP_BYTES = MAX_HTTP_BYTES
_HTTP_READ_CHUNK = HTTP_READ_CHUNK


def _api_host() -> str:
    try:
        return skillset_origin()
    except ValueError as exc:
        raise SkillHubMarketError(
            f"invalid skillset origin: {exc}",
            kind=SkillHubMarketErrorKind.UPSTREAM_FAILED,
        ) from exc


def _api_url(path: str, params: dict[str, Any] | None = None) -> str:
    url = f"{_api_host()}/{path.lstrip('/')}"
    if params:
        url = f"{url}?{urlencode(params)}"
    return url


def _http_get(url: str, *, accept: str) -> bytes:
    req = Request(
        url,
        headers={
            "Accept": accept,
            "User-Agent": "happyclaw-expert-skillhub/1.0",
        },
    )
    try:
        with urlopen(req, timeout=_HTTP_TIMEOUT) as resp:
            return _read_response_limited(resp, url=url)
    except HTTPError as exc:
        if exc.code == 404:
            raise SkillHubMarketError(
                "SkillHub resource not found",
                kind=SkillHubMarketErrorKind.NOT_FOUND,
            ) from exc
        raise SkillHubMarketError(
            f"SkillHub request failed: HTTP {exc.code}",
            kind=SkillHubMarketErrorKind.UPSTREAM_FAILED,
        ) from exc
    except TimeoutError as exc:
        raise SkillHubMarketError(
            "SkillHub request timed out",
            kind=SkillHubMarketErrorKind.UPSTREAM_TIMEOUT,
        ) from exc
    except URLError as exc:
        reason = str(getattr(exc, "reason", "") or exc)
        reason_l = reason.lower()
        if looks_like_ssl_error(reason):
            raise SkillHubMarketError(
                "SkillHub request failed: SSL error",
                kind=SkillHubMarketErrorKind.SSL_ERROR,
            ) from exc
        kind = (
            SkillHubMarketErrorKind.UPSTREAM_TIMEOUT
            if "timed out" in reason_l or "timeout" in reason_l
            else SkillHubMarketErrorKind.UPSTREAM_FAILED
        )
        raise SkillHubMarketError(
            "SkillHub request failed",
            kind=kind,
        ) from exc
    except OSError as exc:
        if looks_like_ssl_error(exc):
            raise SkillHubMarketError(
                "SkillHub request failed: SSL error",
                kind=SkillHubMarketErrorKind.SSL_ERROR,
            ) from exc
        raise SkillHubMarketError(
            "SkillHub request failed",
            kind=SkillHubMarketErrorKind.UPSTREAM_FAILED,
        ) from exc


def _read_response_limited(resp: Any, *, url: str) -> bytes:
    content_length = resp.headers.get("Content-Length")
    if content_length:
        try:
            declared = int(content_length)
        except ValueError:
            declared = -1
        if declared > _MAX_HTTP_BYTES:
            raise SkillHubMarketError(
                f"SkillHub response too large for {url}",
                kind=SkillHubMarketErrorKind.PACKAGE_TOO_LARGE,
            )
    chunks: list[bytes] = []
    total = 0
    while True:
        chunk = resp.read(_HTTP_READ_CHUNK)
        if not chunk:
            break
        total += len(chunk)
        if total > _MAX_HTTP_BYTES:
            raise SkillHubMarketError(
                f"SkillHub response too large for {url}",
                kind=SkillHubMarketErrorKind.PACKAGE_TOO_LARGE,
            )
        chunks.append(chunk)
    return b"".join(chunks)


def _http_json_get(url: str) -> Any:
    payload = _http_get(url, accept="application/json")
    try:
        return json.loads(payload.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError) as exc:
        raise SkillHubMarketError(
            "SkillHub returned invalid JSON",
            kind=SkillHubMarketErrorKind.UPSTREAM_BAD_PAYLOAD,
        ) from exc


def _download_skillset_package(slug: str) -> bytes:
    url = _api_url(f"/api/v1/skillsets/{quote(slug, safe='')}/download")
    return _http_get(url, accept="application/zip,*/*")
