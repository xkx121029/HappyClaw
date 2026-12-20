"""Code sandbox: isolated copy, path guard, diff and approval evidence."""

from __future__ import annotations

from pathlib import Path

import pytest

from happyclaw.infra.errors import ErrorCode, HappyClawError
from happyclaw.infra.evolution.code_lab import CodeLab
from happyclaw.infra.utils.paths import PathLayout


def _repo(tmp_path: Path) -> Path:
    root = tmp_path / "repo"
    (root / "src").mkdir(parents=True)
    (root / "node_modules" / "left-pad").mkdir(parents=True)
    (root / ".git").mkdir(parents=True)
    (root / "README.md").write_text("# demo\n", encoding="utf-8")
    (root / "src" / "app.py").write_text("print('old')\n", encoding="utf-8")
    (root / "node_modules" / "left-pad" / "index.js").write_text("module.exports = 1\n")
    (root / ".git" / "config").write_text("[core]\n")
    return root


@pytest.fixture()
def lab(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> CodeLab:
    root = _repo(tmp_path)
    monkeypatch.setenv("HAPPYCLAW_EVOLUTION_CODE", "1")
    monkeypatch.setenv("HAPPYCLAW_EVOLUTION_CODE_ROOT", str(root))
    return CodeLab(paths=PathLayout(tmp_path / "home"))


def test_copy_excludes_ignored_directories(lab: CodeLab) -> None:
    job = lab.create_job(agent_id="main", goal="修 bug")
    work = Path(job.work_dir)
    assert (work / "README.md").is_file()
    assert (work / "src" / "app.py").is_file()
    assert not (work / "node_modules").exists()
    assert not (work / ".git").exists()


def test_write_read_and_diff(lab: CodeLab) -> None:
    job = lab.create_job(agent_id="main", goal="改输出")
    lab.write_file(job.id, "src/app.py", "print('new')\n")

    assert lab.read_file(job.id, "src/app.py") == "print('new')\n"
    diff = lab.diff(job.id)
    assert "-print('old')" in diff
    assert "+print('new')" in diff


def test_path_traversal_is_rejected(lab: CodeLab) -> None:
    job = lab.create_job(agent_id="main", goal="越界")
    with pytest.raises(HappyClawError) as excinfo:
        lab.read_file(job.id, "../../README.md")
    assert excinfo.value.code == ErrorCode.EVOLUTION_TARGET_INVALID


def test_unsupported_check_is_rejected(lab: CodeLab) -> None:
    job = lab.create_job(agent_id="main", goal="跑检查")
    with pytest.raises(HappyClawError) as excinfo:
        lab.run_checks(job.id, ["curl-evil"])
    assert excinfo.value.code == ErrorCode.EVOLUTION_CHECK_UNSUPPORTED


def test_approve_writes_evidence_without_touching_source(lab: CodeLab, tmp_path: Path) -> None:
    job = lab.create_job(agent_id="main", goal="产出补丁")
    lab.write_file(job.id, "src/app.py", "print('new')\n")

    approved = lab.approve(job.id)
    assert approved.status == "approved"
    job_dir = tmp_path / "home" / "evolution" / "code" / job.id
    assert "print('new')" in (job_dir / "patch.diff").read_text(encoding="utf-8")
    assert "产出补丁" in (job_dir / "evidence.md").read_text(encoding="utf-8")
    # The source repository is never modified.
    assert (tmp_path / "repo" / "src" / "app.py").read_text(encoding="utf-8") == "print('old')\n"


def test_discard_marks_job_finished(lab: CodeLab) -> None:
    job = lab.create_job(agent_id="main", goal="放弃")
    discarded = lab.discard(job.id)
    assert discarded.status == "discarded"
    with pytest.raises(HappyClawError):
        lab.write_file(job.id, "README.md", "nope\n")


def test_disabled_switch_blocks_jobs(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.delenv("HAPPYCLAW_EVOLUTION_CODE", raising=False)
    monkeypatch.delenv("HAPPYCLAW_EVOLUTION_CODE_ROOT", raising=False)
    lab = CodeLab(paths=PathLayout(tmp_path / "home"))
    with pytest.raises(HappyClawError) as excinfo:
        lab.create_job(agent_id="main", goal="关闭")
    assert excinfo.value.code == ErrorCode.EVOLUTION_CODE_DISABLED
