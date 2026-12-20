"""Integration tests: /api/evolution and the upgrade-guard endpoints."""

from __future__ import annotations

import json
import os
import shutil
import subprocess
from typing import Any

import pytest

from happyclaw.infra.setup.self_update import get_local_version
from happyclaw.infra.utils.paths import PathLayout
from tests.support.app import happyclaw_client
from tests.support.auth import auth_header, bootstrap_admin

needs_git = pytest.mark.skipif(
    shutil.which("git") is None, reason="git is required for the L2 merge test"
)

BODY = (
    "# 新准则\n\n"
    + "\n".join(f"## 规则 {index}\n\n遇到工具失败先重试一次，再汇报原因。" for index in range(40))
    + "\n"
)
SMALL_BODY = "# 精简版\n\n## 只保留一条原则\n"


def _proposal(agent_id: str, content: str, title: str = "改进") -> dict[str, Any]:
    return {
        "agent_id": agent_id,
        "kind": "soul",
        "target_path": "SOUL.md",
        "title": title,
        "rationale": "最近两次任务在工具失败后直接放弃",
        "content": content,
    }


async def test_status_and_targets(env_with_main_agent: Any) -> None:
    c, srv, auth, agent_id = env_with_main_agent

    status = await c.get("/api/evolution/status", headers=auth)
    assert status.status_code == 200
    payload = status.json()
    assert payload["enabled"] is True
    assert payload["code_lab"]["enabled"] is False
    assert payload["current_version"]
    assert payload["counts"] == {"proposals": 0, "pending": 0}

    targets = await c.get(
        "/api/evolution/targets", params={"agent_id": agent_id}, headers=auth
    )
    assert targets.status_code == 200
    paths = {item["path"] for item in targets.json()["targets"]}
    assert {"SOUL.md", "AGENTS.md", "MEMORY.md", "USER.md"} <= paths


async def test_proposal_apply_and_revert(env_with_main_agent: Any) -> None:
    c, srv, auth, agent_id = env_with_main_agent
    soul = srv.paths.agent_workspace(agent_id) / "SOUL.md"

    created = await c.post(
        "/api/evolution/proposals", headers=auth, json=_proposal(agent_id, BODY)
    )
    assert created.status_code == 200
    proposal = created.json()
    assert proposal["status"] == "ready"
    assert proposal["gate"]["status"] == "pass"

    detail = await c.get(f"/api/evolution/proposals/{proposal['id']}", headers=auth)
    assert detail.status_code == 200
    assert "+# 新准则" in detail.json()["diff"]

    applied = await c.post(
        f"/api/evolution/proposals/{proposal['id']}/apply", headers=auth, json={}
    )
    assert applied.status_code == 200
    assert applied.json()["status"] == "applied"
    assert len(applied.json()["versions"]) == 1
    assert soul.read_text(encoding="utf-8") == BODY

    # After applying, the file already holds the new body: the detail diff must
    # still show what changed (it is computed against the pre-apply snapshot).
    after = await c.get(f"/api/evolution/proposals/{proposal['id']}", headers=auth)
    assert "+# 新准则" in after.json()["diff"]

    reverted = await c.post(
        f"/api/evolution/proposals/{proposal['id']}/revert", headers=auth
    )
    assert reverted.status_code == 200
    assert reverted.json()["status"] == "reverted"


async def test_warn_requires_confirmation(env_with_main_agent: Any) -> None:
    c, srv, auth, agent_id = env_with_main_agent

    first = await c.post(
        "/api/evolution/proposals", headers=auth, json=_proposal(agent_id, BODY, "先铺好长文")
    )
    assert first.status_code == 200
    first_id = first.json()["id"]
    applied = await c.post(
        f"/api/evolution/proposals/{first_id}/apply", headers=auth, json={}
    )
    assert applied.status_code == 200

    # A much shorter rewrite trips the shrink warning and must not apply blindly.
    second = await c.post(
        "/api/evolution/proposals", headers=auth, json=_proposal(agent_id, SMALL_BODY, "大幅精简")
    )
    assert second.status_code == 200
    second_id = second.json()["id"]
    assert second.json()["gate"]["status"] == "warn"

    blocked = await c.post(
        f"/api/evolution/proposals/{second_id}/apply", headers=auth, json={}
    )
    assert blocked.status_code == 409
    assert blocked.json()["error"]["code"] == "EVOLUTION_GATE_FAILED"
    assert blocked.json()["error"]["details"]["issues"]

    forced = await c.post(
        f"/api/evolution/proposals/{second_id}/apply", headers=auth, json={"force": True}
    )
    assert forced.status_code == 200
    assert forced.json()["gate"]["status"] == "warn"
    assert forced.json()["status"] == "applied"


async def test_gate_refusal_and_reject(env_with_main_agent: Any) -> None:
    c, srv, auth, agent_id = env_with_main_agent

    bad = await c.post(
        "/api/evolution/proposals",
        headers=auth,
        json=_proposal(agent_id, BODY) | {"target_path": "../escape.md"},
    )
    assert bad.status_code == 400
    assert bad.json()["error"]["code"] == "EVOLUTION_TARGET_INVALID"

    created = await c.post(
        "/api/evolution/proposals", headers=auth, json=_proposal(agent_id, BODY, "将被拒绝")
    )
    proposal_id = created.json()["id"]
    rejected = await c.post(
        f"/api/evolution/proposals/{proposal_id}/reject",
        headers=auth,
        json={"reason": "不需要"},
    )
    assert rejected.status_code == 200
    assert rejected.json()["status"] == "rejected"

    blocked = await c.post(
        f"/api/evolution/proposals/{proposal_id}/apply", headers=auth, json={}
    )
    assert blocked.status_code == 409
    assert blocked.json()["error"]["code"] == "EVOLUTION_GATE_FAILED"


async def test_code_sandbox_is_off_by_default(env_with_main_agent: Any) -> None:
    c, srv, auth, agent_id = env_with_main_agent

    response = await c.post(
        "/api/evolution/code/jobs",
        headers=auth,
        json={"agent_id": agent_id, "goal": "随便试试"},
    )
    assert response.status_code == 403
    assert response.json()["error"]["code"] == "EVOLUTION_CODE_DISABLED"


async def test_signals_are_empty_without_failures(env_with_main_agent: Any) -> None:
    c, srv, auth, agent_id = env_with_main_agent

    response = await c.get(
        "/api/evolution/signals", params={"agent_id": agent_id}, headers=auth
    )
    assert response.status_code == 200
    assert response.json()["signals"] == []


async def test_code_sandbox_flow(
    env_with_main_agent: Any, tmp_path: Any, monkeypatch: Any
) -> None:
    c, srv, auth, agent_id = env_with_main_agent
    repo = tmp_path / "repo"
    repo.mkdir()
    (repo / "sample.py").write_bytes(b"VALUE = 1\n")
    (repo / "test_sample.py").write_bytes(
        b"from sample import VALUE\n\n\ndef test_value():\n    assert VALUE == 1\n"
    )
    monkeypatch.setenv("HAPPYCLAW_EVOLUTION_CODE", "1")
    monkeypatch.setenv("HAPPYCLAW_EVOLUTION_CODE_ROOT", str(repo))

    created = await c.post(
        "/api/evolution/code/jobs",
        headers=auth,
        json={"agent_id": agent_id, "goal": "把常量改成 2"},
    )
    assert created.status_code == 200
    job_id = created.json()["id"]

    files = await c.get(
        f"/api/evolution/code/jobs/{job_id}/files", params={"path": ""}, headers=auth
    )
    assert files.status_code == 200
    names = {entry["name"] for entry in files.json()["entries"]}
    assert {"sample.py", "test_sample.py"} <= names

    read = await c.get(
        f"/api/evolution/code/jobs/{job_id}/file",
        params={"path": "sample.py"},
        headers=auth,
    )
    assert read.status_code == 200
    assert read.json()["content"].replace("\r\n", "\n") == "VALUE = 1\n"

    checks = await c.post(
        f"/api/evolution/code/jobs/{job_id}/checks",
        headers=auth,
        json={"checks": ["pytest"]},
    )
    assert checks.status_code == 200
    result = checks.json()["checks"][0]
    assert result["name"] == "pytest"
    assert result["ok"] is True
    assert result["exit_code"] == 0

    written = await c.put(
        f"/api/evolution/code/jobs/{job_id}/file",
        headers=auth,
        json={"path": "sample.py", "content": "VALUE = 2\n"},
    )
    assert written.status_code == 200

    diff = await c.get(f"/api/evolution/code/jobs/{job_id}/diff", headers=auth)
    assert diff.status_code == 200
    assert "-VALUE = 1" in diff.json()["diff"]
    assert "+VALUE = 2" in diff.json()["diff"]

    approved = await c.post(f"/api/evolution/code/jobs/{job_id}/approve", headers=auth)
    assert approved.status_code == 200
    assert approved.json()["status"] == "approved"
    patch = srv.paths.root / "evolution" / "code" / job_id / "patch.diff"
    assert "+VALUE = 2" in patch.read_text(encoding="utf-8")
    # The source repository is untouched.
    assert (repo / "sample.py").read_bytes() == b"VALUE = 1\n"

    # L3 requires the build switch, which is off by default.
    build = await c.post(f"/api/evolution/code/jobs/{job_id}/build", headers=auth)
    assert build.status_code == 409
    assert build.json()["error"]["code"] == "EVOLUTION_BUILD_DISABLED"

    # L2 requires a higher trust level; the default L1 refuses the merge.
    merge = await c.post(f"/api/evolution/code/jobs/{job_id}/merge", headers=auth)
    assert merge.status_code == 409
    assert merge.json()["error"]["code"] == "EVOLUTION_MERGE_BLOCKED"


@needs_git
async def test_l2_merge_lands_on_evolution_auto(
    env_with_main_agent: Any, tmp_path: Any, monkeypatch: Any
) -> None:
    c, _srv, auth, agent_id = env_with_main_agent
    repo = tmp_path / "git-repo"
    repo.mkdir()
    (repo / "sample.py").write_bytes(b"VALUE = 1\n")
    env = {
        **os.environ,
        "GIT_AUTHOR_NAME": "evolution",
        "GIT_AUTHOR_EMAIL": "evolution@example.test",
        "GIT_COMMITTER_NAME": "evolution",
        "GIT_COMMITTER_EMAIL": "evolution@example.test",
    }

    def _git(*args: str) -> None:
        subprocess.run(
            ["git", *args], cwd=str(repo), check=True, capture_output=True, env=env
        )

    _git("init", "-q")
    _git("add", "-A")
    _git("commit", "-q", "-m", "init")
    monkeypatch.setenv("HAPPYCLAW_EVOLUTION_CODE", "1")
    monkeypatch.setenv("HAPPYCLAW_EVOLUTION_CODE_ROOT", str(repo))
    monkeypatch.setenv("GIT_AUTHOR_NAME", "evolution")
    monkeypatch.setenv("GIT_AUTHOR_EMAIL", "evolution@example.test")
    monkeypatch.setenv("GIT_COMMITTER_NAME", "evolution")
    monkeypatch.setenv("GIT_COMMITTER_EMAIL", "evolution@example.test")

    created = await c.post(
        "/api/evolution/code/jobs",
        headers=auth,
        json={"agent_id": agent_id, "goal": "把常量改成 2"},
    )
    job_id = created.json()["id"]
    await c.put(
        f"/api/evolution/code/jobs/{job_id}/file",
        headers=auth,
        json={"path": "sample.py", "content": "VALUE = 2\n"},
    )
    approved = await c.post(f"/api/evolution/code/jobs/{job_id}/approve", headers=auth)
    assert approved.status_code == 200

    policy = await c.patch(
        "/api/evolution/policy", headers=auth, json={"trust_level": "L2"}
    )
    assert policy.json()["effective_level"] == "L2"

    merged = await c.post(f"/api/evolution/code/jobs/{job_id}/merge", headers=auth)
    assert merged.status_code == 200, merged.text
    body = merged.json()
    assert body["applied"] is True
    assert body["branch"] == "evolution/auto"
    assert (repo / "sample.py").read_bytes() == b"VALUE = 2\n"
    branch = subprocess.run(
        ["git", "rev-parse", "--abbrev-ref", "HEAD"],
        cwd=str(repo),
        check=True,
        capture_output=True,
        text=True,
        env=env,
    ).stdout.strip()
    assert branch == "evolution/auto"

    # Clean up the policy so later tests see the default again.
    await c.patch("/api/evolution/policy", headers=auth, json={"trust_level": "L1"})

    # A dirty worktree blocks the next merge instead of touching the repository.
    (repo / "dirty.txt").write_text("wip\n", encoding="utf-8")
    blocked = await c.post(f"/api/evolution/code/jobs/{job_id}/merge", headers=auth)
    assert blocked.status_code == 409
    assert blocked.json()["error"]["code"] == "EVOLUTION_MERGE_BLOCKED"


async def test_path_traversal_in_sandbox_is_rejected(
    env_with_main_agent: Any, tmp_path: Any, monkeypatch: Any
) -> None:
    c, srv, auth, agent_id = env_with_main_agent
    repo = tmp_path / "repo2"
    repo.mkdir()
    (repo / "sample.py").write_bytes(b"VALUE = 1\n")
    monkeypatch.setenv("HAPPYCLAW_EVOLUTION_CODE", "1")
    monkeypatch.setenv("HAPPYCLAW_EVOLUTION_CODE_ROOT", str(repo))

    created = await c.post(
        "/api/evolution/code/jobs", headers=auth, json={"agent_id": agent_id, "goal": "越界"}
    )
    job_id = created.json()["id"]

    escaped = await c.get(
        f"/api/evolution/code/jobs/{job_id}/file",
        params={"path": "../../etc/passwd"},
        headers=auth,
    )
    assert escaped.status_code == 400
    assert escaped.json()["error"]["code"] == "EVOLUTION_TARGET_INVALID"


async def test_boot_confirms_a_pending_upgrade(tmp_happyclaw_home: Any) -> None:
    """A pending attempt that matches the running version is confirmed at boot."""
    paths = PathLayout(tmp_happyclaw_home)
    current = get_local_version()
    attempts_dir = paths.root / "evolution" / "upgrades"
    attempts_dir.mkdir(parents=True, exist_ok=True)
    (attempts_dir / "attempts.json").write_text(
        json.dumps(
            [
                {
                    "id": "01PENDINGATTEMPT",
                    "from_version": "0.0.1",
                    "to_version": current,
                    "channel": "stable",
                    "auto": False,
                    "status": "pending",
                    "boots": 0,
                    "started_at": 1,
                    "finished_at": None,
                    "error": None,
                    "rollback_recommended": False,
                }
            ]
        ),
        encoding="utf-8",
    )

    async with happyclaw_client(tmp_happyclaw_home) as (client, _srv):
        await bootstrap_admin(client, tmp_happyclaw_home)
        auth = await auth_header(client)
        response = await client.get("/api/update/attempts", headers=auth)

    body = response.json()
    assert body["attempts"][0]["status"] == "confirmed"
    assert body["last_good_version"] == current


async def test_upgrade_attempts_and_policy(env_admin_client: Any) -> None:
    c, auth = env_admin_client

    attempts = await c.get("/api/update/attempts", headers=auth)
    assert attempts.status_code == 200
    body = attempts.json()
    assert body["attempts"] == []
    assert body["last_good_version"] is None
    assert body["rollback_target"] is None

    rollback = await c.post("/api/update/rollback", headers=auth)
    assert rollback.status_code == 409
    assert rollback.json()["error"]["code"] == "EVOLUTION_ROLLBACK_UNAVAILABLE"

    policy = await c.get("/api/update/policy", headers=auth)
    assert policy.status_code == 200
    assert policy.json() == {
        "auto_check": True,
        "auto_install": False,
        "rollback_on_failure": True,
    }

    patched = await c.patch(
        "/api/update/policy", headers=auth, json={"auto_install": True}
    )
    assert patched.status_code == 200
    assert patched.json()["auto_install"] is True
    assert patched.json()["auto_check"] is True

    reset = await c.patch(
        "/api/update/policy", headers=auth, json={"auto_install": False}
    )
    assert reset.json()["auto_install"] is False


async def test_evolution_policy_roundtrip(env_with_main_agent: Any) -> None:
    c, _srv, auth, _agent_id = env_with_main_agent

    got = await c.get("/api/evolution/policy", headers=auth)
    assert got.status_code == 200
    payload = got.json()
    assert payload["trust_level"] == "L1"
    assert payload["effective_level"] == "L1"
    assert payload["trust_root_ok"] is True

    patched = await c.patch(
        "/api/evolution/policy",
        headers=auth,
        json={"trust_level": "L2", "paused": True},
    )
    assert patched.status_code == 200
    body = patched.json()
    assert body["trust_level"] == "L2"
    assert body["paused"] is True
    # L2 needs the code sandbox, which is off in tests: downgraded, not rejected.
    assert body["effective_level"] == "L1"
    assert body["downgrade_reason"] == "code_lab_disabled"

    reset = await c.patch(
        "/api/evolution/policy",
        headers=auth,
        json={"trust_level": "L1", "paused": False},
    )
    assert reset.json()["effective_level"] == "L1"


async def test_issues_and_run_once(env_with_main_agent: Any) -> None:
    c, _srv, auth, agent_id = env_with_main_agent

    issues = await c.get("/api/evolution/issues", headers=auth)
    assert issues.status_code == 200
    assert issues.json()["issues"] == []

    missing = await c.post("/api/evolution/issues/nope/dismiss", headers=auth)
    assert missing.status_code == 404
    assert missing.json()["error"]["code"] == "EVOLUTION_ISSUE_NOT_FOUND"

    run = await c.post(
        "/api/evolution/run-once", params={"agent_id": agent_id}, headers=auth
    )
    assert run.status_code == 200
    assert run.json()["skipped"] in {"empty", "no_generator"}


async def test_versions_and_eval_endpoints(env_with_main_agent: Any) -> None:
    c, _srv, auth, agent_id = env_with_main_agent

    versions = await c.get("/api/evolution/versions", headers=auth)
    assert versions.status_code == 200
    assert versions.json() == {"current": None, "versions": []}

    created = await c.post(
        "/api/evolution/proposals", headers=auth, json=_proposal(agent_id, BODY)
    )
    proposal_id = created.json()["id"]
    evaluation = await c.get(f"/api/evolution/eval/{proposal_id}", headers=auth)
    assert evaluation.status_code == 200
    assert evaluation.json()["eval"] is None
