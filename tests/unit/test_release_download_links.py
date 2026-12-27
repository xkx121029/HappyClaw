"""tests/unit/test_release_download_links.py"""

from __future__ import annotations

import importlib.util
from pathlib import Path

_SCRIPT = Path(__file__).resolve().parents[2] / "scripts" / "release_download_links.py"


def _load():
    spec = importlib.util.spec_from_file_location("release_download_links", _SCRIPT)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def test_split_tag_accepts_with_or_without_v() -> None:
    mod = _load()
    assert mod.split_tag("0.9.31") == ("v0.9.31", "0.9.31")
    assert mod.split_tag("v0.9.31") == ("v0.9.31", "0.9.31")


def test_render_download_section_matches_github_asset_names() -> None:
    mod = _load()
    body = mod.render_download_section("0.9.31")
    base = "https://github.com/xkx121029/HappyClaw/releases/download/v0.9.31"
    assert f"{base}/HappyClaw-desktop-windows-amd64-0.9.31.exe" in body
    assert f"{base}/HappyClaw-desktop-windows-arm64-0.9.31.exe" in body
    assert f"{base}/HappyClaw-portable-windows-amd64-0.9.31.zip" in body
    assert f"{base}/HappyClaw-portable-windows-arm64-0.9.31.zip" in body
    assert f"{base}/HappyClaw-desktop-darwin-arm64-0.9.31.dmg" in body
    assert f"{base}/HappyClaw-desktop-darwin-amd64-0.9.31.dmg" in body
    assert f"{base}/HappyClaw-portable-darwin-arm64-0.9.31.zip" in body
    assert f"{base}/HappyClaw-portable-darwin-amd64-0.9.31.zip" in body
    # Linux ships deb (default) and rpm.
    for arch in ("amd64", "arm64"):
        for ext in ("deb", "rpm"):
            assert f"{base}/HappyClaw-desktop-linux-{arch}-0.9.31.{ext}" in body
    assert "AppImage" not in body
    assert f"{base}/HappyClaw-portable-linux-amd64-0.9.31.zip" in body
    assert f"{base}/HappyClaw-portable-linux-arm64-0.9.31.zip" in body
    assert "ghcr.io/xkx121029/happyclaw:0.9.31` (`:latest`)" in body
    assert "ghcr.io/xkx121029/happyclaw:0.9.31-full" in body
    assert "-full-0.9.31." not in body
    assert "browser extra only" in body
    assert "pip install" not in body
    assert "## Downloads" in body


def test_download_links_follow_the_fork(monkeypatch) -> None:
    # GitHub Actions sets GITHUB_REPOSITORY, so a fork's release notes must point
    # at the fork, not at upstream.
    monkeypatch.setenv("GITHUB_REPOSITORY", "liukewia/HappyClaw")
    mod = _load()
    body = mod.render_download_section("1.0.3b1")
    assert "https://github.com/liukewia/HappyClaw/releases/download/v1.0.3b1/" in body
    assert "https://github.com/xkx121029/HappyClaw/" not in body
