"""Unit tests for ``ui.nav`` / ``ui.pages`` / ``ui.invoke`` parsing."""

from __future__ import annotations

import textwrap
from pathlib import Path

from happyclaw.infra.agents.plugins.constants import (
    PLUGIN_UI_INVOKE_MAX_TOOLS,
    PLUGIN_UI_INVOKE_MIN_TIMEOUT_SECONDS,
    PLUGIN_UI_NAV_NO_PAGES,
    PLUGIN_UI_PAGE_REASON_DUPLICATE,
    PLUGIN_UI_PAGE_REASON_ID,
)
from happyclaw.infra.agents.plugins.metadata import parse_plugin_ui_meta


def _plugin(tmp_path: Path, ui_yaml: str) -> Path:
    root = tmp_path / "demo"
    (root / "ui" / "dist").mkdir(parents=True)
    (root / "ui" / "dist" / "index.js").write_text("export function setup() {}\n", encoding="utf-8")
    (root / "main.py").write_text("def setup(ctx):\n    pass\n", encoding="utf-8")
    (root / "icon.svg").write_text("<svg xmlns='http://www.w3.org/2000/svg'/>", encoding="utf-8")
    (root / "plugin.yaml").write_text(
        "id: demo\nversion: 0.1.0\nname: Demo\nkind: tool\nentry: main.py\n"
        "ui:\n  entry: ui/dist/index.js\n"
        + textwrap.indent(textwrap.dedent(ui_yaml), "  "),
        encoding="utf-8",
    )
    return root


def test_parses_nav_pages_and_invoke(tmp_path: Path) -> None:
    root = _plugin(
        tmp_path,
        """\
        nav:
          id: bilibili
          title:
            zh: B站
            en: Bilibili
          icon: icon.svg
          order: 430
        pages:
          - id: workbench
            title:
              zh: 工作台
              en: Workbench
          - id: account
            path: me
        invoke:
          tools: [bili_search, bili_search, bili_video]
          timeout_seconds: 2
        """,
    )
    ui = parse_plugin_ui_meta(root)
    assert ui is not None
    assert ui["nav"]["id"] == "bilibili"
    assert ui["nav"]["title"] == "B站"
    assert ui["nav"]["icon"].endswith("/api/plugins/demo/ui/icon.svg")
    assert ui["nav"]["order"] == 430
    assert [p["id"] for p in ui["pages"]] == ["workbench", "account"]
    assert ui["pages"][1]["path"] == "me"
    assert all(p["supported"] for p in ui["pages"])
    assert ui["invoke"]["tools"] == ["bili_search", "bili_video"]
    assert ui["invoke"]["timeout_seconds"] == PLUGIN_UI_INVOKE_MIN_TIMEOUT_SECONDS


def test_rejects_bad_ids_and_duplicates(tmp_path: Path) -> None:
    root = _plugin(
        tmp_path,
        """\
        nav:
          id: demo-nav
        pages:
          - id: "bad id"
          - id: ok
          - id: ok
        """,
    )
    ui = parse_plugin_ui_meta(root)
    assert ui is not None
    reasons = [p["reason_code"] for p in ui["pages"]]
    assert reasons == [PLUGIN_UI_PAGE_REASON_ID, None, PLUGIN_UI_PAGE_REASON_DUPLICATE]
    assert ui["pages"][0]["supported"] is False


def test_nav_is_disabled_without_usable_pages(tmp_path: Path) -> None:
    root = _plugin(
        tmp_path,
        """\
        nav:
          id: demo-nav
        pages:
          - id: "!!"
        """,
    )
    ui = parse_plugin_ui_meta(root)
    assert ui is not None
    assert ui["nav"]["supported"] is False
    assert ui["nav"]["reason_code"] == PLUGIN_UI_NAV_NO_PAGES


def test_invoke_caps_tools_and_clamps_timeout(tmp_path: Path) -> None:
    names = ", ".join(f"tool_{index}" for index in range(PLUGIN_UI_INVOKE_MAX_TOOLS + 5))
    root = _plugin(
        tmp_path,
        f"""\
        nav:
          id: demo-nav
        pages:
          - id: home
        invoke:
          tools: [{names}]
          timeout_seconds: 99999
        """,
    )
    ui = parse_plugin_ui_meta(root)
    assert ui is not None
    assert len(ui["invoke"]["tools"]) == PLUGIN_UI_INVOKE_MAX_TOOLS
    assert ui["invoke"]["timeout_seconds"] == 900.0


def test_no_ui_block_returns_none_like_payload(tmp_path: Path) -> None:
    root = _plugin(tmp_path, "")
    ui = parse_plugin_ui_meta(root)
    assert ui is not None
    assert ui["pages"] == []
    assert ui["nav"] is None
    assert ui["invoke"]["tools"] == []
