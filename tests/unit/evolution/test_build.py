"""Build: artifact inspection and the sandbox build stage."""

from __future__ import annotations

from pathlib import Path
from types import SimpleNamespace

import pytest

from happyclaw.infra.evolution.artifact import inspect_artifact, version_from_filename
from happyclaw.infra.evolution.code_lab import CodeLab
from happyclaw.infra.utils.paths import PathLayout


def test_version_from_filename() -> None:
    assert version_from_filename("happyclaw-1.2.3-py3-none-any.whl") == "1.2.3"
    assert version_from_filename("broken") == ""


def test_inspect_artifact(tmp_path: Path) -> None:
    artifact = tmp_path / "demo-1.0.0-py3-none-any.whl"
    artifact.write_bytes(b"wheel-bytes")
    info = inspect_artifact(artifact)
    assert info["name"] == artifact.name
    assert info["size"] == len(b"wheel-bytes")
    assert len(info["sha256"]) == 64
    assert info["version"] == "1.0.0"


@pytest.fixture()
def lab(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> CodeLab:
    root = tmp_path / "repo"
    (root / "src").mkdir(parents=True)
    (root / "pyproject.toml").write_text("[build-system]\n", encoding="utf-8")
    monkeypatch.setenv("HAPPYCLAW_EVOLUTION_CODE", "1")
    monkeypatch.setenv("HAPPYCLAW_EVOLUTION_CODE_ROOT", str(root))
    return CodeLab(paths=PathLayout(tmp_path / "home"))


def test_build_records_artifact(lab: CodeLab, monkeypatch: pytest.MonkeyPatch) -> None:
    job = lab.create_job(agent_id="main", goal="build")

    def fake_run(command, cwd=None, **kwargs):  # noqa: ANN001, ANN003
        dist = Path(cwd) / "dist"
        dist.mkdir(parents=True, exist_ok=True)
        (dist / "demo-1.2.3-py3-none-any.whl").write_bytes(b"wheel")
        return SimpleNamespace(returncode=0, stdout="ok", stderr="")

    monkeypatch.setattr("happyclaw.infra.evolution.code_lab.subprocess.run", fake_run)
    built = lab.build(job.id)
    assert built.build is not None
    assert built.build["ok"] is True
    assert built.build["version"] == "1.2.3"
    assert built.stage == "built"


def test_build_failure_is_recorded(lab: CodeLab, monkeypatch: pytest.MonkeyPatch) -> None:
    job = lab.create_job(agent_id="main", goal="build")

    def fake_run(command, cwd=None, **kwargs):  # noqa: ANN001, ANN003
        return SimpleNamespace(returncode=1, stdout="", stderr="boom")

    monkeypatch.setattr("happyclaw.infra.evolution.code_lab.subprocess.run", fake_run)
    built = lab.build(job.id)
    assert built.build is not None
    assert built.build["ok"] is False
    assert "boom" in built.build["error"]
    assert built.stage == "build_failed"
