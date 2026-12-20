"""Bao's planner: turn one requirement into a single-expert or team plan.

The planner is deterministic first: capability tags, model readiness, load and
project scope produce an explainable score for every candidate. When no expert
covers the requirement, the caller may create a generated expert from the
returned ``generated`` spec (``visibility='run'``) and plan with it.
"""

from __future__ import annotations

import logging
import os
from dataclasses import dataclass, field
from pathlib import PurePosixPath
from typing import Any

from happyclaw.infra.agents.capabilities import (
    capabilities_for_row,
    capability_summary,
    infer_domains,
    looks_like_team_request,
)
from happyclaw.infra.agents.teams import is_team_agent
from happyclaw.infra.agents.workspace.dir import workspace_dir_from_config_json
from happyclaw.infra.utils.host_dirs import host_path_text

logger = logging.getLogger(__name__)

AUTO_CONFIDENCE = 0.75
CONFIRM_CONFIDENCE = 0.5
MIN_MEMBER_SCORE = 0.15
MAX_TEAM_MEMBERS = 3
DEFAULT_PROJECT_KEY = "default"

_BUSY_STATES = frozenset({"running", "starting", "stopping", "reloading"})

_DOMAIN_ROLE = {
    "coding": "实现",
    "testing": "测试",
    "ops": "运维",
    "research": "调研",
    "writing": "写作",
    "data": "数据",
    "design": "设计",
    "docs": "文档",
    "meeting": "会议",
    "security": "安全",
    "product": "产品",
    "finance": "财务",
    "legal": "法务",
    "browser": "浏览器",
    "desktop": "桌面",
    "mobile": "移动端",
}


@dataclass(frozen=True)
class PlanMember:
    agent_id: str
    name: str
    role: str
    reason: str
    score: float

    def to_dict(self) -> dict[str, Any]:
        return {
            "agent_id": self.agent_id,
            "name": self.name,
            "role": self.role,
            "reason": self.reason,
            "score": round(self.score, 3),
        }


@dataclass
class Plan:
    mode: str
    members: list[PlanMember]
    confidence: float
    reason: str
    domains: list[str]
    needs_target: bool = False
    candidates: list[dict[str, Any]] = field(default_factory=list)
    generated: dict[str, Any] | None = None

    def to_dict(self) -> dict[str, Any]:
        return {
            "mode": self.mode,
            "members": [member.to_dict() for member in self.members],
            "confidence": round(self.confidence, 3),
            "reason": self.reason,
            "domains": list(self.domains),
            "needs_target": self.needs_target,
            "candidates": list(self.candidates),
            "generated": self.generated,
        }


def _norm_path(value: str) -> str:
    text = str(value or "").replace("\\", "/").rstrip("/")
    return text.casefold() if os.name == "nt" else text


def _project_identity(workspace_dir: str, default_root: str) -> tuple[str, str, bool]:
    normalized = _norm_path(workspace_dir)
    root = _norm_path(default_root)
    if not normalized or normalized == root or normalized.startswith(f"{root}/"):
        return DEFAULT_PROJECT_KEY, "", True
    name = PurePosixPath(normalized).name or normalized
    return f"ws:{normalized}", name, False


def _visible_rows(server: Any, user: Any) -> list[Any]:
    registry = server.app_runtime.agent_registry
    owned = registry.list_agents(user.id)
    shared = server.services.agent_repo.list_shared(
        exclude_user_id=user.id,
        viewer_user_id=None if getattr(user, "is_admin", False) else user.id,
    )
    return list({row.agent_id: row for row in [*shared, *owned]}.values())


def _team_member_ids(server: Any, rows: list[Any]) -> set[str]:
    registry = server.app_runtime.agent_registry
    teams = getattr(registry, "teams", None)
    if teams is None:
        return set()
    members: set[str] = set()
    for row in rows:
        if is_team_agent(row):
            try:
                members.update(teams.member_ids(row.agent_id))
            except Exception:  # noqa: BLE001 - a broken roster must not break planning
                continue
    return members


def _row_project(server: Any, row: Any) -> tuple[str, str]:
    try:
        path = workspace_dir_from_config_json(
            row.config_json,
            paths=server.paths,
            agent_id=row.agent_id,
            ensure=False,
        )
    except Exception:  # noqa: BLE001 - fall back to the default project
        return DEFAULT_PROJECT_KEY, ""
    key, name, _is_default = _project_identity(host_path_text(path), host_path_text(server.paths.agents_dir))
    return key, name


def _model_ready(server: Any, row: Any) -> bool:
    registry = server.app_runtime.agent_registry
    harness_manager = getattr(registry, "_harness_manager", None)
    if getattr(harness_manager, "shared_factory", None):
        return True
    return bool(str(row.default_model or "").strip())


def _domain_overlap(required: list[str], available: list[str]) -> int:
    return len(set(required) & set(available))


def _role_for(domains: list[str]) -> str:
    for domain in domains:
        role = _DOMAIN_ROLE.get(domain)
        if role:
            return role
    return "执行"


def _reason_for(
    *,
    required: list[str],
    caps: dict[str, Any],
    name_hit: bool,
    project_hit: bool,
    model_ready: bool,
    idle: bool,
) -> str:
    parts: list[str] = []
    overlap = sorted(set(required) & set(caps.get("domains") or []))
    if overlap:
        parts.append(f"覆盖 {'、'.join(overlap)}")
    if caps.get("skills"):
        parts.append(f"带 {len(caps['skills'])} 项技能")
    if name_hit:
        parts.append("需求里点名了它")
    if project_hit:
        parts.append("在同一项目")
    if not model_ready:
        parts.append("未配置模型")
    if not idle:
        parts.append("当前忙碌")
    return "，".join(parts) or "通用能力可用"


def _score_candidate(
    *,
    row: Any,
    text_cf: str,
    required: list[str],
    project_key: str | None,
    caps: dict[str, Any],
    model_ready: bool,
    row_project_key: str,
) -> tuple[float, list[str], bool, bool, bool]:
    domains = list(caps.get("domains") or [])
    overlap = _domain_overlap(required, domains)
    domain_score = overlap / max(1, len(required)) if required else 0.0
    name_hit = bool(str(row.name or "").strip()) and str(row.name).casefold() in text_cf
    project_hit = bool(project_key) and row_project_key == project_key
    idle = str(row.last_state or "idle") not in _BUSY_STATES
    score = (
        0.45 * domain_score
        + 0.20 * (1.0 if model_ready else 0.0)
        + 0.15 * (1.0 if idle else 0.0)
        + 0.12 * (1.0 if name_hit else 0.0)
        + 0.08 * (1.0 if project_hit else 0.0)
    )
    if not required and not name_hit:
        # No signal at all: keep the score low so the caller asks the user.
        score = min(score, 0.3)
    reasons = [
        _reason_for(
            required=required,
            caps=caps,
            name_hit=name_hit,
            project_hit=project_hit,
            model_ready=model_ready,
            idle=idle,
        )
    ]
    return score, reasons, name_hit, project_hit, idle


def build_plan(
    server: Any,
    user: Any,
    text: str,
    *,
    scope: str = "global",
    project_key: str | None = None,
    allow_generated: bool = True,
) -> Plan:
    """Return a plan; never dispatch or mutate the registry."""
    text = str(text or "").strip()
    text_cf = text.casefold()
    required = infer_domains(text)
    rows = _visible_rows(server, user)
    member_ids = _team_member_ids(server, rows)

    candidates: list[tuple[float, Any, dict[str, Any], list[str]]] = []
    for row in rows:
        if is_team_agent(row):
            continue
        # Bao orchestrates; it is never an execution candidate.
        if str(getattr(row, "kind", "expert") or "expert") == "bao":
            continue
        if row.agent_id in member_ids:
            continue
        if str(getattr(row, "visibility", "library") or "library") == "run":
            continue
        caps = capabilities_for_row(row)
        row_key, _row_name = _row_project(server, row)
        if scope == "project" and project_key and row_key != project_key:
            continue
        model_ready = _model_ready(server, row)
        score, reasons, _name_hit, _project_hit, _idle = _score_candidate(
            row=row,
            text_cf=text_cf,
            required=required,
            project_key=project_key,
            caps=caps,
            model_ready=model_ready,
            row_project_key=row_key,
        )
        candidates.append((score, row, caps, reasons))

    candidates.sort(key=lambda item: item[0], reverse=True)

    payload: list[dict[str, Any]] = []
    for score, row, caps, reasons in candidates[:8]:
        payload.append(
            {
                "agent_id": row.agent_id,
                "name": row.name,
                "score": round(score, 3),
                "reasons": reasons,
                "capabilities": caps,
                "summary": capability_summary(caps),
                "state": str(row.last_state or "unknown"),
                "model_ready": _model_ready(server, row),
            }
        )

    has_domain_match = any(
        _domain_overlap(required, list(caps.get("domains") or [])) > 0
        for _score, _row, caps, _reasons in candidates
    )
    if required and not has_domain_match and allow_generated:
        generated = _generated_spec(text, required, rows)
        return Plan(
            mode="single",
            members=[],
            confidence=0.4,
            reason="没有匹配的现成专家，建议按需求生成一个临时专家",
            domains=required,
            needs_target=True,
            candidates=payload,
            generated=generated,
        )
    if not candidates or candidates[0][0] < MIN_MEMBER_SCORE:
        if allow_generated and required:
            generated = _generated_spec(text, required, rows)
            return Plan(
                mode="single",
                members=[],
                confidence=0.4,
                reason="没有匹配的现成专家，建议按需求生成一个临时专家",
                domains=required,
                needs_target=True,
                candidates=payload,
                generated=generated,
            )
        return Plan(
            mode="single",
            members=[],
            confidence=0.0,
            reason="没有可用的专家",
            domains=required,
            needs_target=True,
            candidates=payload,
        )

    if looks_like_team_request(text, required):
        picked: list[PlanMember] = []
        used_domains: set[str] = set()
        for score, row, caps, reasons in candidates:
            if len(picked) >= MAX_TEAM_MEMBERS:
                break
            if score < MIN_MEMBER_SCORE:
                continue
            domains = list(caps.get("domains") or [])
            # Prefer members that add a domain the team does not cover yet.
            if picked and domains and set(domains) <= used_domains:
                continue
            used_domains.update(domains)
            picked.append(
                PlanMember(
                    agent_id=row.agent_id,
                    name=row.name,
                    role=_role_for(domains),
                    reason=reasons[0],
                    score=score,
                )
            )
        if len(picked) >= 2:
            confidence = min(1.0, sum(member.score for member in picked) / len(picked))
            return Plan(
                mode="team",
                members=picked,
                confidence=confidence,
                reason=f"需求覆盖 {'、'.join(required) or '多个能力'}，建议 {len(picked)} 人组团",
                domains=required,
                candidates=payload,
            )

    top_score, top_row, top_caps, top_reasons = candidates[0]
    return Plan(
        mode="single",
        members=[
            PlanMember(
                agent_id=top_row.agent_id,
                name=top_row.name,
                role=_role_for(list(top_caps.get("domains") or [])),
                reason=top_reasons[0],
                score=top_score,
            )
        ],
        confidence=min(1.0, top_score),
        reason=top_reasons[0],
        domains=required,
        needs_target=top_score < CONFIRM_CONFIDENCE,
        candidates=payload,
    )


def _generated_spec(text: str, domains: list[str], rows: list[Any]) -> dict[str, Any]:
    """Describe the temporary expert the API should create for this run."""
    label = _DOMAIN_ROLE.get(domains[0], "任务") if domains else "任务"
    model = next(
        (str(row.default_model) for row in rows if str(row.default_model or "").strip()),
        None,
    )
    return {
        "name": f"{label}专家",
        "description": text[:200],
        "template_name": "default",
        "default_model": model,
        "capabilities": {
            "domains": domains,
            "tools": [],
            "skills": [],
            "model_tier": "standard",
            "io": {},
        },
        "visibility": "run",
        "origin": "generated",
    }


__all__ = [
    "AUTO_CONFIDENCE",
    "CONFIRM_CONFIDENCE",
    "MAX_TEAM_MEMBERS",
    "MIN_MEMBER_SCORE",
    "Plan",
    "PlanMember",
    "build_plan",
]
