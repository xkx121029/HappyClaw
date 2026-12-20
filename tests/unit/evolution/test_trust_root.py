"""Trust root: pin, verify and tamper detection."""

from __future__ import annotations

from pathlib import Path

from happyclaw.infra.evolution.trust_root import TRUST_ROOT, pin, verify
from happyclaw.infra.utils.paths import PathLayout


def _root(tmp_path: Path) -> Path:
    root = tmp_path / "pkg"
    for relative in TRUST_ROOT:
        path = root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("x", encoding="utf-8")
    return root


def test_pin_and_verify(tmp_path: Path) -> None:
    root = _root(tmp_path)
    paths = PathLayout(tmp_path / "home")
    pin(paths, root=root)
    assert verify(paths, root=root) == (True, [])

    (root / TRUST_ROOT[0]).write_text("y", encoding="utf-8")
    ok, changed = verify(paths, root=root)
    assert ok is False
    assert changed == [TRUST_ROOT[0]]


def test_unpinned_is_trusted(tmp_path: Path) -> None:
    assert verify(PathLayout(tmp_path / "home"), root=tmp_path) == (True, [])
