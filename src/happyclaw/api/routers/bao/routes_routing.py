from __future__ import annotations

import json
import logging
from typing import Any

from fastapi import APIRouter, Depends

from happyclaw.api.deps import current_user, get_server
from happyclaw.api.routers.bao.common import _parse_model_json, _text_matches
from happyclaw.api.routers.bao.constants import _BUSY_STATES, DEFAULT_SESSION_LIMIT
from happyclaw.api.routers.bao.models import BaoRouteBody
from happyclaw.api.routers.bao.snapshot import (
    _candidates_payload,
    _decision,
    _needs_target,
    _overview_payload,
    _pick_router_agent,
    _project_of_session,
)
from happyclaw.infra.errors import ErrorCode, HappyClawError
from happyclaw.infra.utils.llm_text import ainvoke_text

router = APIRouter()
logger = logging.getLogger("happyclaw.api.routers.bao")


async def _model_route(
    server: Any,
    *,
    text: str,
    projects: list[dict[str, Any]],
) -> tuple[dict[str, Any] | None, dict[str, Any]]:
    """One lightweight model call used only when determinism asked for a target.

    Returns ``(decision, attempt)``. ``decision`` is ``None`` whenever the model
    is unavailable, fails, or is not confident enough — the caller then keeps
    ``needs_target`` instead of force-dispatching.
    """
    picked = _pick_router_agent(server, projects)
    if picked is None:
        return None, {
            "tried": False,
            "code": "model_unavailable",
            "detail": "no runnable agent with a configured model",
        }
    runtime_agent, model_agent_id = picked
    catalog = _candidates_payload(projects)
    # Team members are not dispatchable targets; never let the fallback model
    # pick one and hand the user a guaranteed 409.
    catalog["agents"] = [
        agent for agent in catalog["agents"] if agent.get("direct_dispatchable", True)
    ]
    system = (
        "You are Bao's routing fallback. Pick exactly one destination from the "
        "catalog. Never invent agent_id or thread_id. Prefer continuing an "
        "existing session when the request clearly refers to it; otherwise "
        "choose an agent and create_thread=true. If you are not confident, "
        "return confidence below 0.6. Reply with JSON only: "
        '{"agent_id": str, "thread_id": str|null, "create_thread": bool, '
        '"confidence": number, "reason": str}'
    )
    human = f"Catalog:\n{json.dumps(catalog, ensure_ascii=False)}\n\nUser request:\n{text}"
    # Only the fallback model call needs langchain; keep it off the boot path.
    from langchain_core.messages import HumanMessage, SystemMessage  # noqa: PLC0415

    model_name = "unknown"
    try:
        config = getattr(runtime_agent, "config", None)
        model_ref = config.pick_default_model_ref() if config is not None else None
        model_name = str(getattr(model_ref, "model", None) or model_ref or "unknown")
        llm = runtime_agent.model_factory.get(model_ref)
        raw = await ainvoke_text(
            llm,
            [SystemMessage(content=system), HumanMessage(content=human)],
            timeout=8.0,
        )
    except Exception as exc:  # noqa: BLE001 - fallback must never break routing
        logger.warning("bao route model call failed: %s", exc)
        return None, {
            "tried": True,
            "code": "model_failed",
            "detail": str(exc)[:200],
        }

    parsed = _parse_model_json(raw)
    if parsed is None:
        return None, {
            "tried": True,
            "code": "model_failed",
            "detail": "model returned non-JSON output",
        }

    try:
        confidence = float(parsed.get("confidence") or 0)
    except (TypeError, ValueError):
        confidence = 0.0
    note = str(parsed.get("reason") or "")[:200]
    if confidence < 0.6:
        return None, {
            "tried": True,
            "code": "model_unsure",
            "detail": note or f"confidence {confidence:.2f} below 0.6",
        }

    agent_id = str(parsed.get("agent_id") or "").strip()
    project = next(
        (p for p in projects if any(a["agent_id"] == agent_id for a in p["agents"])),
        None,
    )
    if project is None:
        return None, {
            "tried": True,
            "code": "model_unsure",
            "detail": f"agent {agent_id or '<empty>'} is not in the candidate catalog",
        }
    agent = next(a for a in project["agents"] if a["agent_id"] == agent_id)
    if agent.get("direct_dispatchable") is False:
        return None, {
            "tried": True,
            "code": "model_unsure",
            "detail": f"agent {agent_id} is a team member and cannot be dispatched directly",
        }
    thread_id = str(parsed.get("thread_id") or "").strip()
    create_thread = bool(parsed.get("create_thread"))
    session: dict[str, Any] | None = None
    if thread_id:
        session = next(
            (
                item
                for item in project["sessions"]
                if item["thread_id"] == thread_id and item["agent_id"] == agent_id
            ),
            None,
        )
        if session is None:
            return None, {
                "tried": True,
                "code": "model_unsure",
                "detail": f"thread {thread_id} does not belong to agent {agent_id}",
            }
    elif not create_thread:
        return None, {
            "tried": True,
            "code": "model_unsure",
            "detail": "model chose neither an existing thread nor a new thread",
        }

    decision = _decision(
        project,
        agent,
        session,
        code="model_route",
        params={
            "model": model_name,
            "confidence": round(confidence, 2),
            "note": note or "model fallback",
        },
    )
    return decision, {
        "tried": True,
        "code": "model_route",
        "detail": f"{model_agent_id} -> {agent_id}",
    }


@router.post("/route", summary="Decide where Bao should dispatch a task")
async def route_task(
    body: BaoRouteBody,
    user: Any = Depends(current_user),
    server: Any = Depends(get_server),
) -> dict[str, Any]:
    """Deterministic Router decision.

    Bao only decides *where* work goes; execution stays with the target
    conversation through ``/dispatch``. Matching order: explicit session title,
    expert name, project name, then the most recent (preferably active)
    conversation in scope. When the request is genuinely ambiguous we return
    ``needs_target`` with candidates instead of guessing. Only after the
    deterministic chain asks for a target do we spend one lightweight model call
    on a second opinion; if that is not confident either, ``needs_target`` stays.
    """
    text = body.text.strip()
    if not text:
        raise HappyClawError(ErrorCode.SLASH_BAD_ARGS, "task text is empty")

    overview = _overview_payload(server, user, DEFAULT_SESSION_LIMIT)
    projects: list[dict[str, Any]] = overview["projects"]
    if not projects:
        return _needs_target(
            "no_project",
            projects=[],
            attempt={
                "tried": False,
                "code": "no_candidates",
                "detail": "no visible project or session",
            },
        )

    candidates = projects
    if body.scope == "project":
        key = body.project_key or projects[0]["key"]
        candidates = [p for p in projects if p["key"] == key] or [projects[0]]
    text_cf = text.casefold()

    matched_project: dict[str, Any] | None = None
    project_hits = [p for p in candidates if _text_matches(text_cf, p["name"])]
    if project_hits:
        matched_project = project_hits[0]
        candidates = project_hits

    sessions = [s for p in candidates for s in p["sessions"]]
    session_hits = [s for s in sessions if _text_matches(text_cf, s["title"])]
    if session_hits:
        session = max(session_hits, key=lambda s: int(s["last_active"] or 0))
        project, agent = _project_of_session(candidates, session)
        return _decision(
            project,
            agent,
            session,
            code="session_title",
            params={"title": session["title"] or ""},
        )

    agent_hits: list[tuple[dict[str, Any], dict[str, Any]]] = [
        (project, agent)
        for project in candidates
        for agent in project["agents"]
        if _text_matches(text_cf, agent["name"])
    ]
    if agent_hits:
        project, agent = agent_hits[0]
        owned = [s for s in project["sessions"] if s["agent_id"] == agent["agent_id"]]
        if owned:
            session = max(owned, key=lambda s: int(s["last_active"] or 0))
            return _decision(
                project,
                agent,
                session,
                code="agent_name",
                params={"agent": agent["name"], "title": session["title"] or ""},
            )
        if agent["model_ready"]:
            return _decision(
                project,
                agent,
                None,
                code="agent_name_new_thread",
                params={"agent": agent["name"]},
            )

    if sessions:
        active = [s for s in sessions if s["turn_active"] or s["awaiting_user"]]
        pool = active or sessions
        session = max(pool, key=lambda s: int(s["last_active"] or 0))
        project, agent = _project_of_session(candidates, session)
        base = "project_name" if matched_project else "scope"
        code = f"{base}_{'active' if active else 'recent'}_session"
        return _decision(
            project,
            agent,
            session,
            code=code,
            params={"title": session["title"] or "", "project": project["name"] or ""},
        )

    # No conversation to continue: create one, but only if the destination is
    # unambiguous (a single scoped project, or the user named one).
    agent_pairs = [(project, agent) for project in candidates for agent in project["agents"]]
    runnable = [pair for pair in agent_pairs if pair[1]["model_ready"]]
    if runnable:
        if body.scope == "global" and not matched_project and len(projects) > 1:
            decision, attempt = await _model_route(server, text=text, projects=projects)
            if decision is not None:
                return {**decision, "model_attempt": attempt}
            return _needs_target(
                "ambiguous_project",
                projects=projects,
                attempt=attempt,
            )
        runnable.sort(key=lambda pair: 0 if pair[1]["state"] in _BUSY_STATES else 1)
        project, agent = runnable[0]
        return _decision(
            project,
            agent,
            None,
            code="new_thread",
            params={"project": project["name"] or "", "agent": agent["name"]},
        )

    decision, attempt = await _model_route(server, text=text, projects=candidates)
    if decision is not None:
        return {**decision, "model_attempt": attempt}
    return _needs_target("no_agent", projects=candidates, attempt=attempt)
