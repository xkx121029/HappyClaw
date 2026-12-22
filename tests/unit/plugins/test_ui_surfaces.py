from __future__ import annotations

from pathlib import Path

import pytest

from happyclaw.infra.agents.plugins.constants import (
    DSH_UI_SURFACE_REASON,
    DSH_UI_SURFACE_REASON_CODE,
    PLUGIN_UI_SLOTS,
)
from happyclaw.infra.agents.plugins.manager import PluginManager
from happyclaw.infra.agents.plugins.metadata import _parse_ui_surfaces, parse_plugin_ui_meta
from happyclaw.infra.errors import HappyClawError


def _write_plugin(root: Path, ui_body: str) -> Path:
    plugin_dir = root / "surface-demo"
    plugin_dir.mkdir(parents=True)
    (plugin_dir / "plugin.yaml").write_text(
        "id: surface-demo\nversion: 0.1.0\nname: Surface Demo\nkind: tool\n"
        "entry: main.py\nui:\n  entry: ui/dist/index.js\n" + ui_body,
        encoding="utf-8",
    )
    (plugin_dir / "main.py").write_text("def setup(ctx):\n    pass\n", encoding="utf-8")
    ui_dir = plugin_dir / "ui" / "dist"
    ui_dir.mkdir(parents=True)
    (ui_dir / "index.js").write_text("export function setup() {}\n", encoding="utf-8")
    return plugin_dir


def test_parse_ui_surfaces_keeps_supported_slot() -> None:
    assert _parse_ui_surfaces([{"id": "card", "slot": "home.sidebar", "title": "卡片"}]) == [
        {
            "id": "card",
            "slot": "home.sidebar",
            "title": "卡片",
            "supported": True,
            "reason_code": None,
        }
    ]


def test_parse_ui_surfaces_reports_unknown_slot_and_duplicates() -> None:
    parsed = _parse_ui_surfaces(
        [
            {"id": "card", "slot": "home.sidebar"},
            {"id": "card", "slot": "chat.messages.top"},
            {"id": "floating", "slot": "does.not.exist"},
            {"id": "../escape", "slot": "home.sidebar"},
        ]
    )
    assert [item["id"] for item in parsed] == ["card", "card", "floating"]
    assert parsed[0]["supported"] is True
    assert parsed[1]["supported"] is False
    assert parsed[1]["reason_code"] == "SURFACE_DUPLICATE_ID"
    assert parsed[2]["supported"] is False
    assert parsed[2]["reason_code"] == "SURFACE_SLOT_UNKNOWN"


def test_parse_plugin_ui_meta_reads_surfaces(tmp_path: Path) -> None:
    plugin_dir = _write_plugin(
        tmp_path,
        "  surfaces:\n    - id: card\n      slot: home.sidebar\n      title: 实时\n",
    )
    meta = parse_plugin_ui_meta(plugin_dir)
    assert meta is not None
    assert meta["entry"] == "ui/dist/index.js"
    assert meta["surfaces"][0]["title"] == "实时"
    assert meta["surfaces"][0]["supported"] is True


def test_plugin_ui_slots_are_the_ones_the_dashboard_mounts() -> None:
    assert PLUGIN_UI_SLOTS == (
        "home.sidebar",
        "chat.messages.top",
        "conversation.view",
        "conversation.input.left",
        "conversation.input.overlay",
        "settings.section",
        "settings.plugins.tab",
        "plugins.detail.section",
        "main",
        "main.conversation",
    )


def test_install_bundled_rejects_path_traversal(tmp_path: Path) -> None:
    mgr = PluginManager(plugins_dir=tmp_path / "plugins", config_path=tmp_path / "config.json")
    with pytest.raises(HappyClawError):
        mgr.install_bundled("../outside")


def _bundled_root() -> Path:
    return (
        Path(__file__).resolve().parents[3]
        / "src"
        / "happyclaw"
        / "infra"
        / "agents"
        / "plugins"
        / "bundled"
    )


def test_market_stays_browsable_when_portal_is_down(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    from happyclaw.infra.agents.plugins import catalog as catalog_module
    from happyclaw.infra.market.errors import PortalMarketError

    def offline() -> None:
        raise PortalMarketError("offline", network=True)

    monkeypatch.setattr(catalog_module, "default_bundled_plugins_root", _bundled_root)
    monkeypatch.setattr(catalog_module, "list_market_plugins", offline)
    mgr = PluginManager(plugins_dir=tmp_path / "plugins", config_path=tmp_path / "config.json")

    rows = mgr.list_market("zh")
    assert [row["id"] for row in rows] == ["task-progress-monitor"]
    assert rows[0]["source"] == "bundled"
    assert rows[0]["install_kind"] == "bundled"


def test_install_bundled_force_replaces_existing_copy(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    from happyclaw.infra.agents.plugins import catalog as catalog_module

    monkeypatch.setattr(catalog_module, "default_bundled_plugins_root", _bundled_root)
    mgr = PluginManager(plugins_dir=tmp_path / "plugins", config_path=tmp_path / "config.json")
    mgr.install_bundled("task-progress-monitor")
    with pytest.raises(HappyClawError):
        mgr.install_bundled("task-progress-monitor")
    assert mgr.install_bundled("task-progress-monitor", force=True).manifest.id == (
        "task-progress-monitor"
    )


def test_install_bundled_then_uninstall_leaves_no_surface(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The shipped progress plugin installs, advertises its slot, then cleans up."""
    from happyclaw.infra.agents.plugins import catalog as catalog_module

    monkeypatch.setattr(catalog_module, "default_bundled_plugins_root", _bundled_root)
    mgr = PluginManager(plugins_dir=tmp_path / "plugins", config_path=tmp_path / "config.json")

    loaded = mgr.install_bundled("task-progress-monitor")
    assert loaded.manifest.id == "task-progress-monitor"
    installed_dir = mgr.plugin_dir("task-progress-monitor")
    assert installed_dir is not None
    ui = parse_plugin_ui_meta(installed_dir)
    assert ui is not None
    assert ui["surfaces"][0]["id"] == "task-progress"
    assert ui["surfaces"][0]["slot"] == "home.sidebar"
    assert ui["surfaces"][0]["supported"] is True
    row = next(item for item in mgr.list_installed() if item["id"] == "task-progress-monitor")
    assert row["ui"]["surfaces"][0]["supported"] is True

    mgr.uninstall("task-progress-monitor")
    assert mgr.plugin_dir("task-progress-monitor") is None
    assert not installed_dir.exists()


def test_dsh_runtime_status_explains_missing_ui_surface(tmp_path: Path) -> None:
    """DSH is not a failure: the payload always carries an explicit reason."""
    mgr = PluginManager(plugins_dir=tmp_path / "plugins", config_path=tmp_path / "config.json")
    status = mgr._dsh_runtime_status("dsh:not-installed")
    assert status["surface_supported"] is False
    assert status["surface_reason_code"] == DSH_UI_SURFACE_REASON_CODE
    assert status["surface_reason"] == DSH_UI_SURFACE_REASON
