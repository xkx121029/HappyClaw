"""Self-evolution API: proposals, gate, evaluation, issues and the code sandbox."""

from __future__ import annotations

import asyncio
from pathlib import Path
from typing import Any

from fastapi import APIRouter, Depends, Query
from pydantic import BaseModel, Field

from happyclaw.api.deps import get_server, require_permission
from happyclaw.infra.errors import ErrorCode, HappyClawError
from happyclaw.infra.evolution import audit as evolution_audit
from happyclaw.infra.evolution.apply_flow import apply_with_eval
from happyclaw.infra.evolution.canary import CanaryRunner
from happyclaw.infra.evolution.code_lab import CodeLab
from happyclaw.infra.evolution.eval.golden import load_suite
from happyclaw.infra.evolution.eval.metrics import EvalStore
from happyclaw.infra.evolution.eval.runner import EvalRunner
from happyclaw.infra.evolution.flags import code_lab_enabled
from happyclaw.infra.evolution.loop import EvolutionRuntime, build_runtime
from happyclaw.infra.evolution.merge import RepoMerger
from happyclaw.infra.evolution.mining import IssueQueue
from happyclaw.infra.evolution.policy import effective_level, read_policy, write_policy
from happyclaw.infra.evolution.promote import Promoter
from happyclaw.infra.evolution.service import EvolutionService
from happyclaw.infra.evolution.targets import evolution_root
from happyclaw.infra.setup.self_update import get_local_version
from happyclaw.infra.setup.upgrade_guard import UpgradeGuard

router = APIRouter(prefix="/evolution", tags=["evolution"])


class ProposalCreateBody(BaseModel):
    agent_id: str = Field(..., description="Expert id whose workspace file is proposed")
    kind: str = Field(..., description="soul | agents | memory | skill")
    target_path: str = Field(..., description="Workspace-relative file path")
    title: str = ""
    rationale: str = ""
    content: str = Field(..., description="Complete new file body")
    evidence: dict[str, Any] | None = None


class ApplyBody(BaseModel):
    force: bool = Field(False, description="Apply despite gate warnings")


class RejectBody(BaseModel):
    reason: str = ""


class CodeJobCreateBody(BaseModel):
    agent_id: str = "main"
    goal: str = ""


class CodeFileBody(BaseModel):
    path: str
    content: str


class ChecksBody(BaseModel):
    checks: list[str] = Field(default_factory=list)


class PolicyBody(BaseModel):
    trust_level: str | None = None
    auto_apply: bool | None = None
    eval_on_apply: bool | None = None
    mine_interval_s: int | None = None
    daily_issue_limit: int | None = None
    daily_apply_limit: int | None = None
    task_timeout_s: int | None = None
    max_consecutive_failures: int | None = None
    build_enabled: bool | None = None
    canary_timeout_s: int | None = None
    paused: bool | None = None


class PromoteBody(BaseModel):
    version: str | None = None


class MergeBody(BaseModel):
    branch: str | None = None


def _settings(server: Any) -> Any:
    services = getattr(server, "services", None)
    return getattr(services, "settings_repo", None) if services is not None else None


def _service(server: Any) -> EvolutionService:
    services = server.services
    bao_repo = getattr(services, "bao_task_repo", None) if services is not None else None
    return EvolutionService(
        paths=server.paths, settings_repo=_settings(server), bao_repo=bao_repo
    )


def _lab(server: Any) -> CodeLab:
    return CodeLab(paths=server.paths)


def _policy(server: Any) -> dict[str, Any]:
    return read_policy(_settings(server))


def _trust_ok(server: Any) -> bool:
    return bool(getattr(server, "evolution_trust_ok", True))


def _effective(server: Any) -> tuple[str, str | None]:
    policy = _policy(server)
    return effective_level(
        policy,
        code_lab=code_lab_enabled(),
        build=bool(policy.get("build_enabled")),
        canary=True,
        trust_ok=_trust_ok(server),
    )


def _policy_payload(server: Any) -> dict[str, Any]:
    level, reason = _effective(server)
    return {
        **_policy(server),
        "effective_level": level,
        "downgrade_reason": reason,
        "trust_root_ok": _trust_ok(server),
    }


def _audit_fn(server: Any) -> Any:
    def _record(
        *, action: str, target: str | None = None, payload: dict[str, Any] | None = None
    ) -> None:
        evolution_audit.record(server, action, target=target, payload=payload)

    return _record


def _agent_registry(server: Any) -> Any:
    return getattr(getattr(server, "app_runtime", None), "agent_registry", None)


def _eval_runner(server: Any, agent_id: str) -> EvalRunner | None:
    """Only evaluate when the agent is live and evaluation is enabled."""
    policy = _policy(server)
    if not policy.get("eval_on_apply"):
        return None
    registry = _agent_registry(server)
    if registry is None:
        return None
    try:
        registry.get_agent(agent_id)
    except Exception:  # noqa: BLE001 - not running means "cannot evaluate"
        return None
    return EvalRunner(
        stream=registry.stream,
        timeout_s=int(policy.get("task_timeout_s") or 120),
    )


def _suite(server: Any) -> list[Any]:
    return load_suite(evolution_root(server.paths) / "golden" / "tasks.json")


def _runtime(server: Any, agent_id: str) -> EvolutionRuntime:
    return build_runtime(server, agent_id=agent_id)


def _guard(server: Any) -> UpgradeGuard:
    return UpgradeGuard(paths=server.paths, settings_repo=_settings(server))


@router.get("/status")
async def evolution_status(
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    payload = _service(server).status()
    payload["current_version"] = get_local_version()
    return payload


@router.get("/targets")
async def evolution_targets(
    agent_id: str = Query(...),
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    return {"agent_id": agent_id, "targets": _service(server).targets(agent_id)}


@router.get("/targets/content")
async def read_evolution_target(
    agent_id: str = Query(...),
    kind: str = Query(...),
    path: str = Query(...),
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    content = _service(server).read_target(agent_id=agent_id, kind=kind, target_path=path)
    return {"content": content}


@router.get("/signals")
async def evolution_signals(
    agent_id: str = Query(...),
    limit: int = Query(10, ge=1, le=50),
    server: Any = Depends(get_server),
    user: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    return {
        "agent_id": agent_id,
        "signals": _service(server).signals(
            agent_id=agent_id, user_id=getattr(user, "id", None), limit=limit
        ),
    }


@router.get("/proposals")
async def list_proposals(
    agent_id: str | None = Query(None),
    status: str | None = Query(None),
    limit: int = Query(50, ge=1, le=200),
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    proposals = _service(server).list_proposals(agent_id=agent_id, status=status, limit=limit)
    return {"proposals": [item.to_dict() for item in proposals]}


@router.post("/proposals")
async def create_proposal(
    body: ProposalCreateBody,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    proposal = _service(server).create_proposal(
        agent_id=body.agent_id,
        kind=body.kind,
        target_path=body.target_path,
        title=body.title,
        rationale=body.rationale,
        content=body.content,
        evidence=body.evidence,
    )
    return proposal.to_dict()


@router.get("/proposals/{proposal_id}")
async def get_proposal(
    proposal_id: str,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    service = _service(server)
    proposal = service.get_proposal(proposal_id)
    payload = proposal.to_dict()
    payload["diff"] = service.diff(proposal)
    return payload


@router.post("/proposals/{proposal_id}/evaluate")
async def evaluate_proposal(
    proposal_id: str,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    return _service(server).evaluate(proposal_id).to_dict()


@router.post("/proposals/{proposal_id}/apply")
async def apply_proposal(
    proposal_id: str,
    body: ApplyBody | None = None,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    force = bool(body.force) if body is not None else False
    service = _service(server)
    proposal = service.get_proposal(proposal_id)
    runner = _eval_runner(server, proposal.agent_id)
    updated = await apply_with_eval(
        service=service,
        proposal_id=proposal_id,
        force=force,
        eval_runner=runner,
        eval_store=EvalStore(server.paths) if runner is not None else None,
        suite=_suite(server) if runner is not None else None,
        audit=_audit_fn(server),
    )
    return updated.to_dict()


@router.post("/proposals/{proposal_id}/revert")
async def revert_proposal(
    proposal_id: str,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    return _service(server).revert(proposal_id).to_dict()


@router.post("/proposals/{proposal_id}/reject")
async def reject_proposal(
    proposal_id: str,
    body: RejectBody | None = None,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    reason = body.reason if body is not None else ""
    return _service(server).reject(proposal_id, reason=reason).to_dict()


@router.post("/code/jobs")
async def create_code_job(
    body: CodeJobCreateBody,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    # Copying a repository is IO-heavy: keep it off the event loop.
    job = await asyncio.to_thread(_lab(server).create_job, agent_id=body.agent_id, goal=body.goal)
    return job.to_dict()


@router.get("/code/jobs")
async def list_code_jobs(
    limit: int = Query(20, ge=1, le=100),
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    return {"jobs": [job.to_dict() for job in _lab(server).list_jobs(limit=limit)]}


@router.get("/code/jobs/{job_id}")
async def get_code_job(
    job_id: str,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    return _lab(server).get_job(job_id).to_dict()


@router.get("/code/jobs/{job_id}/files")
async def list_code_files(
    job_id: str,
    path: str = Query(""),
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    return {"path": path, "entries": _lab(server).list_files(job_id, path)}


@router.get("/code/jobs/{job_id}/file")
async def read_code_file(
    job_id: str,
    path: str = Query(...),
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    return {"path": path, "content": _lab(server).read_file(job_id, path)}


@router.put("/code/jobs/{job_id}/file")
async def write_code_file(
    job_id: str,
    body: CodeFileBody,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    return _lab(server).write_file(job_id, body.path, body.content).to_dict()


@router.post("/code/jobs/{job_id}/checks")
async def run_code_checks(
    job_id: str,
    body: ChecksBody,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    # Checks are subprocesses with a 10-minute ceiling: never run them inline.
    job = await asyncio.to_thread(_lab(server).run_checks, job_id, body.checks)
    return job.to_dict()


@router.get("/code/jobs/{job_id}/diff")
async def code_job_diff(
    job_id: str,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    return {"job_id": job_id, "diff": await asyncio.to_thread(_lab(server).diff, job_id)}


@router.post("/code/jobs/{job_id}/approve")
async def approve_code_job(
    job_id: str,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    job = await asyncio.to_thread(_lab(server).approve, job_id)
    return job.to_dict()


@router.post("/code/jobs/{job_id}/discard")
async def discard_code_job(
    job_id: str,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    return _lab(server).discard(job_id).to_dict()


# ---------------------------------------------------------------------------
# Policy, issues, evaluation and self-overwrite
# ---------------------------------------------------------------------------


@router.get("/policy")
async def get_evolution_policy(
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    return _policy_payload(server)


@router.patch("/policy")
async def set_evolution_policy(
    body: PolicyBody,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    values = {key: value for key, value in body.model_dump().items() if value is not None}
    write_policy(_settings(server), values)
    evolution_audit.record(server, "evolution.policy.updated", payload=values)
    return _policy_payload(server)


@router.get("/issues")
async def list_issues(
    agent_id: str | None = Query(None),
    status: str | None = Query(None),
    limit: int = Query(50, ge=1, le=200),
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    queue = IssueQueue(server.paths)
    return {
        "issues": [
            item.to_dict()
            for item in queue.list(agent_id=agent_id, status=status, limit=limit)
        ]
    }


@router.post("/issues/{issue_id}/claim")
async def claim_issue(
    issue_id: str,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    try:
        return IssueQueue(server.paths).claim(issue_id).to_dict()
    except KeyError as exc:
        raise HappyClawError(ErrorCode.EVOLUTION_ISSUE_NOT_FOUND, issue_id) from exc


@router.post("/issues/{issue_id}/dismiss")
async def dismiss_issue(
    issue_id: str,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    try:
        return IssueQueue(server.paths).dismiss(issue_id).to_dict()
    except KeyError as exc:
        raise HappyClawError(ErrorCode.EVOLUTION_ISSUE_NOT_FOUND, issue_id) from exc


@router.post("/run-once")
async def run_evolution_once(
    agent_id: str = Query("main"),
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    result = await _runtime(server, agent_id).tick()
    evolution_audit.record(server, "evolution.run_once", payload=result)
    return result


@router.get("/eval/{proposal_id}")
async def proposal_eval(
    proposal_id: str,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    proposal = _service(server).get_proposal(proposal_id)
    return {"proposal_id": proposal_id, "eval": proposal.evidence.get("eval")}


@router.post("/code/jobs/{job_id}/merge")
async def merge_code_job(
    job_id: str,
    body: MergeBody | None = None,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    """L2: apply an approved patch to the real repository's ``evolution/auto`` branch."""
    level, reason = _effective(server)
    if level not in {"L2", "L3", "L4"}:
        raise HappyClawError(
            ErrorCode.EVOLUTION_MERGE_BLOCKED,
            f"当前生效级别 {level} 不允许自动合并（{reason or 'code_lab_disabled'}）",
        )
    _lab(server).get_job(job_id)
    patch_path = evolution_root(server.paths) / "code" / job_id / "patch.diff"
    if not patch_path.is_file():
        raise HappyClawError(ErrorCode.EVOLUTION_GATE_FAILED, "请先审批并产出补丁")
    branch = body.branch if body is not None and body.branch else None
    merger = RepoMerger(branch=branch) if branch else RepoMerger()
    try:
        result = merger.merge(patch_path.read_text(encoding="utf-8"))
    except HappyClawError as exc:
        evolution_audit.record(
            server, "evolution.code.merge_failed", target=job_id, payload={"reason": exc.message}
        )
        raise
    evolution_audit.record(server, "evolution.code.merged", target=job_id, payload=result)
    return result


@router.post("/code/jobs/{job_id}/build")
async def build_code_job(
    job_id: str,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    policy = _policy(server)
    if not policy.get("build_enabled"):
        raise HappyClawError(
            ErrorCode.EVOLUTION_BUILD_DISABLED,
            "自编译未开启（evolution.build_enabled）",
        )
    job = await asyncio.to_thread(_lab(server).build, job_id)
    evolution_audit.record(
        server, "evolution.build.produced", target=job_id, payload=job.build or {}
    )
    return job.to_dict()


@router.post("/code/jobs/{job_id}/promote")
async def promote_code_job(
    job_id: str,
    body: PromoteBody | None = None,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    job = _lab(server).get_job(job_id)
    level, reason = _effective(server)
    build = job.build or {}
    if not build.get("ok"):
        raise HappyClawError(ErrorCode.EVOLUTION_GATE_FAILED, "请先成功构建产物")
    if level not in {"L3", "L4"}:
        raise HappyClawError(
            ErrorCode.EVOLUTION_GATE_FAILED,
            f"当前生效级别 {level} 不允许自动发布（{reason or 'build_disabled'}）",
        )
    artifact = Path(str(build.get("path") or ""))
    if not artifact.is_file():
        raise HappyClawError(ErrorCode.EVOLUTION_GATE_FAILED, "构建产物不存在")
    version = (body.version if body is not None and body.version else "") or str(
        build.get("version") or ""
    )
    policy = _policy(server)
    canary = CanaryRunner(timeout_s=int(policy.get("canary_timeout_s") or 120))
    result = await canary.check(artifact)
    if not result.ok:
        evolution_audit.record(
            server,
            "evolution.binary.canary_failed",
            target=job_id,
            payload=result.to_dict(),
        )
        raise HappyClawError(
            ErrorCode.EVOLUTION_GATE_FAILED, f"金丝雀失败：{result.detail}"
        )
    promoter = Promoter(paths=server.paths, guard=_guard(server))
    manifest = promoter.stage(artifact, version=version, job_id=job_id)
    promoted = promoter.promote(version)
    evolution_audit.record(
        server,
        "evolution.binary.promoted",
        target=version,
        payload={**manifest, **promoted},
    )
    return {**promoted, "manifest": manifest, "canary": result.to_dict()}


@router.get("/versions")
async def list_versions(
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    promoter = Promoter(paths=server.paths)
    return {"current": promoter.current(), "versions": promoter.versions()}


@router.post("/versions/{version}/rollback")
async def rollback_version(
    version: str,
    server: Any = Depends(get_server),
    _: Any = Depends(require_permission("update")),
) -> dict[str, Any]:
    """Roll back to the named version (the UI always sends one)."""
    try:
        result = Promoter(paths=server.paths).rollback(version)
    except FileNotFoundError as exc:
        raise HappyClawError(
            ErrorCode.EVOLUTION_ROLLBACK_UNAVAILABLE, str(exc)
        ) from exc
    evolution_audit.record(
        server, "evolution.binary.rolled_back", target=version, payload=result
    )
    return result
