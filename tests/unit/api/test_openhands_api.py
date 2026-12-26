"""API-level tests for the backend OpenHands engine endpoints."""

from __future__ import annotations

from pathlib import Path
from unittest.mock import patch

import pytest
from tests.support.app import happyclaw_client

from happyclaw.infra.openhands import OpenHandsError, OpenHandsStatus


@pytest.mark.asyncio
async def test_openhands_status_endpoint(tmp_path: Path) -> None:
    with patch("happyclaw.api.routers.openhands._engine") as factory:
        factory.return_value.status.return_value = OpenHandsStatus(
            available=False, hint="install me"
        )
        async with happyclaw_client(tmp_path) as (client, _server):
            resp = await client.get("/api/openhands/status")
    assert resp.status_code == 200
    assert resp.json()["available"] is False
    assert "install me" in resp.json()["hint"]


@pytest.mark.asyncio
async def test_openhands_run_requires_task(tmp_path: Path) -> None:
    async with happyclaw_client(tmp_path) as (client, _server):
        resp = await client.post("/api/openhands/run", json={"task": ""})
    assert resp.status_code == 422


@pytest.mark.asyncio
async def test_openhands_run_unavailable_returns_503(tmp_path: Path) -> None:
    with patch("happyclaw.api.routers.openhands._engine") as factory:
        factory.return_value.run.side_effect = OpenHandsError("runtime missing")
        async with happyclaw_client(tmp_path) as (client, _server):
            resp = await client.post("/api/openhands/run", json={"task": "fix lint"})
    assert resp.status_code == 503
    assert "runtime missing" in resp.json()["detail"]
