"""Execution layer for login captcha: the only outbound-I/O seam.

Providers stay pure (request spec + verdict); this module owns the HTTP
call, timeout, error -> HappyClawError mapping, and the siteverify test seam.
Ensures a login captcha token against the effective provider.
"""

from __future__ import annotations

import logging
from typing import Any

from happyclaw.infra.auth.captcha.providers import get_provider
from happyclaw.infra.auth.captcha.store import EffectiveCaptcha
from happyclaw.infra.errors import ErrorCode, HappyClawError

logger = logging.getLogger(__name__)

# httpx 冷导入约 0.7s，且只在真正远程校验时才用得上；模块级导入会把它
# 拖进启动预监听路径（server.start → boot_from_services），因此延迟到调用点。
_HTTP_TIMEOUT_SECONDS = 10.0
_HTTP_CONNECT_TIMEOUT_SECONDS = 5.0
_TEST_URLS: dict[str, str] = {}


def set_test_siteverify_url(slug: str, url: str | None) -> None:
    if url is None:
        _TEST_URLS.pop(slug, None)
    else:
        _TEST_URLS[slug] = url


def _failed() -> HappyClawError:
    return HappyClawError(
        ErrorCode.CAPTCHA_FAILED,
        "Captcha verification failed. Try again.",
    )


async def ensure_captcha(
    effective: EffectiveCaptcha, token: str | None, client_ip: str = "unknown"
) -> None:
    provider = get_provider(effective.slug)
    if provider is None or not provider.requires_token:
        return
    if not (token or "").strip():
        raise HappyClawError(
            ErrorCode.CAPTCHA_REQUIRED,
            "This server requires a captcha token to sign in.",
        )
    call = provider.verify_call(
        site_key=effective.site_key,
        secret=effective.secret,
        token=(token or "").strip(),
        client_ip=client_ip,
        cam_id=effective.cam_id,
        cam_key=effective.cam_key,
    )
    url = _TEST_URLS.get(provider.slug) or call.url
    import httpx  # noqa: PLC0415

    timeout = httpx.Timeout(_HTTP_TIMEOUT_SECONDS, connect=_HTTP_CONNECT_TIMEOUT_SECONDS)
    try:
        async with httpx.AsyncClient(timeout=timeout) as client:
            if call.json_body is not None:
                resp = await client.post(url, json=call.json_body, headers=call.headers)
            elif call.method == "GET":
                resp = await client.get(url, params=call.params)
            else:
                resp = await client.post(url, data=call.data)
            body: Any = resp.json()
    except (httpx.HTTPError, ValueError, TypeError) as exc:
        logger.warning("captcha siteverify request failed: %s", exc)
        raise _failed() from None
    if not isinstance(body, dict):
        raise _failed()
    codes = body.get("error-codes") or body.get("error_codes")
    if codes:
        logger.warning("captcha siteverify error-codes=%s", codes)
    provider.interpret(body, min_score=effective.v3_min_score)
