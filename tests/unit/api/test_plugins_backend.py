"""Read-only API surface for the fused plugin backend."""

from __future__ import annotations

from typing import Any

import pytest
from fastapi import FastAPI
from fastapi.responses import JSONResponse
from fastapi.testclient import TestClient

from happyclaw.api.deps import current_user
from happyclaw.api.routers import plugins as plugins_router
from happyclaw.infra.errors import HappyClawError


class FakeSettings:
    def __init__(self) -> None:
        self.values: dict[str, str] = {}

    def get(self, key: str) -> str | None:
        return self.values.get(key)

    def set(self, key: str, value: str) -> None:
        self.values[key] = value

    def delete(self, key: str) -> None:
        self.values.pop(key, None)

    def list_prefix(self, prefix: str) -> dict[str, str]:
        return {key: value for key, value in self.values.items() if key.startswith(prefix)}


class FakeServices:
    def __init__(self) -> None:
        self.settings_repo = FakeSettings()


class FakeManager:
    def list_installed(self) -> list[dict[str, Any]]:
        return [
            {
                "id": "weather",
                "version": "0.1.0",
                "name": "Weather",
                "kind": "tool",
                "enabled": True,
                "loaded": True,
                "tools": [],
            }
        ]

    def list_dsh_installed(self) -> dict[str, Any]:
        return {
            "market_root": "/tmp/market",
            "plugins": [
                {
                    "plugin_id": "dsh:auto-memory",
                    "name": "auto-memory",
                    "version": "1.2.0",
                    "description": "memory",
                    "versions": ["1.2.0"],
                    "install_dir": "/tmp/market/dsh/auto-memory/1.2.0",
                    "source_url": "https://host/index.json",
                    "runtime": {
                        "status": "visible",
                        "error_code": None,
                        "reason": "",
                    },
                }
            ],
        }


class FakeServer:
    _started = True
    app_runtime = None

    def __init__(self) -> None:
        self.plugin_manager = FakeManager()
        self.services = FakeServices()


@pytest.fixture
def client(monkeypatch: pytest.MonkeyPatch) -> TestClient:
    monkeypatch.delenv("HAPPYCLAW_DSH_COMPAT", raising=False)
    server = FakeServer()
    app = FastAPI()
    app.include_router(plugins_router.router)
    app.state.happyclaw_server = server

    @app.exception_handler(HappyClawError)
    async def _happyclaw_error(_request, exc: HappyClawError) -> JSONResponse:
        return JSONResponse(exc.to_envelope(), status_code=exc.status)

    app.dependency_overrides[current_user] = lambda: object()
    return TestClient(app)


def test_backend_defaults_to_happyclaw(client: TestClient) -> None:
    body = client.get("/plugins/backend").json()
    assert body["mode"] == "happyclaw"
    assert body["source"] == "default"
    assert body["available"] == ["happyclaw", "dsh", "fusion"]
    assert body["dsh_runtime"]["enabled"] is False


def test_backend_resolves_agent_override(client: TestClient) -> None:
    server = client.app.state.happyclaw_server
    server.services.settings_repo.set("plugins.backend.agent.a1", "fusion")
    body = client.get("/plugins/backend?agent_id=a1").json()
    assert (body["mode"], body["source"]) == ("fusion", "agent")


def test_backend_reports_invalid_values(client: TestClient) -> None:
    server = client.app.state.happyclaw_server
    server.services.settings_repo.set("plugins.backend.thread.t1", "both")
    body = client.get("/plugins/backend?agent_id=a1&thread_id=t1").json()
    assert body["mode"] == "happyclaw"
    assert body["ignored"] == [{"scope": "thread", "value": "both"}]


def test_unified_list_merges_both_sources(client: TestClient) -> None:
    body = client.get("/plugins/unified").json()
    rows = {row["id"]: row for row in body["plugins"]}
    assert rows["weather"]["source"] == "happyclaw"
    assert rows["dsh:auto-memory"]["source"] == "dsh"
    assert rows["dsh:auto-memory"]["state"] == "visible"
    assert rows["dsh:auto-memory"]["enabled"] is False  # runtime is off


def test_dsh_runtime_reads_the_persisted_preference(
    client: TestClient, monkeypatch: pytest.MonkeyPatch
) -> None:
    from happyclaw.infra.dsh.compat import switch

    server = client.app.state.happyclaw_server
    server.services.settings_repo.set("plugins.dsh.runtime", "1")
    body = client.get("/plugins/dsh/runtime").json()
    assert body["preference"] is True
    # Boot is what copies the preference into the process switch; before that
    # the runtime stays off even though the preference is stored.
    assert body["enabled"] is False
    monkeypatch.setattr(switch, "_RUNTIME_OVERRIDE", True)
    assert client.get("/plugins/dsh/runtime").json()["enabled"] is True
