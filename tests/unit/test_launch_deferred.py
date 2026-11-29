"""Launch composition root must expose config loaded during startup."""

from __future__ import annotations

from pathlib import Path

import pytest

from happyclaw.infra.server import HappyClawServer


@pytest.mark.asyncio
async def test_deferred_start_exposes_config_for_listen(tmp_happyclaw_home: Path, monkeypatch) -> None:
    """``happyclaw run`` reads bind host/port from config after startup."""
    from happyclaw.infra import server as server_module

    guarded = []
    monkeypatch.setattr(server_module, "ensure_nofile_limit", lambda: guarded.append(True))
    original_load_config = server_module.load_config

    def load(path):
        assert guarded == [True]  # Resource guard runs before runtime/config initialization.
        return original_load_config(path)

    monkeypatch.setattr(server_module, "load_config", load)
    srv = HappyClawServer(home=tmp_happyclaw_home)
    await srv.start()
    try:
        # Single-user boot always binds SQLite, so services exist right away.
        assert srv.services is not None
        cfg = srv.config
        assert cfg is not None
        assert isinstance(cfg.port, int)
        assert cfg.bind_host
    finally:
        await srv.stop()
