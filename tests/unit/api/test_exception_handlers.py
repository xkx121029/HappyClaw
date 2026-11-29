"""Exception handlers log server-side HappyClawError details."""

from __future__ import annotations

from pathlib import Path
from unittest.mock import patch

import httpx
import pytest
from tests.support.app import ensure_control_plane_bound, write_happyclaw_config

from happyclaw.api.app import build_app
from happyclaw.infra.errors import ErrorCode, HappyClawError
from happyclaw.infra.server import HappyClawServer


@pytest.fixture
async def client(tmp_path: Path):
    # Disable dashboard so SPA ``/{full_path:path}`` is not mounted; otherwise
    # routes registered after build_app never match (first-match-wins).
    write_happyclaw_config(tmp_path, enable_dashboard=False)
    srv = HappyClawServer(home=tmp_path)
    await srv.start()
    await ensure_control_plane_bound(srv)
    app = build_app(srv)

    # Outside /api so JWT middleware does not intercept.
    @app.get("/_test/happyclaw-500")
    async def _boom() -> None:
        raise HappyClawError(ErrorCode.INTERNAL_ERROR, "jwt secret missing")

    @app.get("/_test/happyclaw-401")
    async def _auth() -> None:
        raise HappyClawError(ErrorCode.AUTH_FAILED, "missing credentials")

    async with httpx.AsyncClient(
        transport=httpx.ASGITransport(app=app), base_url="http://testserver"
    ) as c:
        yield c
    await srv.stop()


async def test_happyclaw_error_5xx_is_logged(client: httpx.AsyncClient) -> None:
    with patch("happyclaw.api.app.logger") as mock_logger:
        r = await client.get("/_test/happyclaw-500", headers={"Accept-Language": "zh"})
    assert r.status_code == 500
    assert r.json()["error"]["message"] == "服务器内部错误。"
    mock_logger.error.assert_called_once()
    args, kwargs = mock_logger.error.call_args
    rendered = args[0] % args[1:]
    assert "INTERNAL_ERROR" in rendered
    assert "jwt secret missing" in rendered
    assert kwargs.get("exc_info") is not None


async def test_happyclaw_error_4xx_is_not_logged(client: httpx.AsyncClient) -> None:
    with patch("happyclaw.api.app.logger") as mock_logger:
        r = await client.get("/_test/happyclaw-401")
    assert r.status_code == 401
    mock_logger.error.assert_not_called()
