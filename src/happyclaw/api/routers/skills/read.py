"""Skills read/transfer endpoints: summaries, detail, package mounts, ZIP export."""

from __future__ import annotations

import asyncio
from typing import Any, cast

from fastapi import Depends, Request
from fastapi.responses import Response
from pydantic import BaseModel, Field

from happyclaw.api.common.agent import require_agent_owner_row
from happyclaw.api.common.content_disposition import content_disposition
from happyclaw.api.deps import current_user, get_server, require_permission
from happyclaw.api.routers.skills.base import router
from happyclaw.api.routers.skills.context import (
    _aread_text,
    _assert_skill_package_group,
    _ctx,
    _guard_package_only_skill_write,
    _persist_disabled,
    _resolve_skill,
    _skill_disable_keys,
    _skill_package_store,
    _skill_transfer_error,
    _summary_dict,
)
from happyclaw.infra.agents.manager import (
    skill_package_ids_list,
)
from happyclaw.infra.agents.manager import (
    skills_disabled_set as _disabled_set,
)
from happyclaw.infra.errors import ErrorCode, HappyClawError
from happyclaw.infra.skills.skill_archive import build_skill_zip, build_skills_zip
from happyclaw.infra.skills.skill_package_store import normalize_copy_policy
from happyclaw.infra.skills.skill_packages import (
    SkillPackageError,
    validate_skill_slug,
)
from happyclaw.infra.skills.skill_transfer import (
    copy_package_skills_to_workspace,
    copy_workspace_skill_to_package,
    read_workspace_skill_files,
)
from happyclaw.infra.utils.frontmatter import parse_frontmatter
from happyclaw.infra.utils.locale import resolve_request_locale

# --- read endpoints ---------------------------------------------------------


@router.get("/agents/{agent_id}/skills")
async def list_skills(
    agent_id: str,
    request: Request,
    as_user: int | None = None,
    user: Any = Depends(current_user),
    server: Any = Depends(get_server),
) -> list[dict[str, Any]]:
    await _ctx(agent_id, user=user, as_user=as_user, server=server, owner_only=False)
    assert server.app_runtime is not None
    return cast(
        list[dict[str, Any]],
        await server.app_runtime.agent_registry.list_skill_summaries(
            agent_id,
            locale=resolve_request_locale(request),
        ),
    )


class SkillPackageMountBody(BaseModel):
    package_ids: list[str]


class CopyPackageSkillsBody(BaseModel):
    skill_slugs: list[str]
    overwrite: bool = False


class CopyWorkspaceSkillBody(BaseModel):
    source_agent_id: str
    slug: str
    overwrite: bool = True


class PushSkillToPackageBody(BaseModel):
    package_id: str
    overwrite: bool = False


@router.get(
    "/agents/{agent_id}/skill-packages",
    summary="List global skill packages mounted on an agent",
)
async def list_skill_package_mounts(
    agent_id: str,
    request: Request,
    as_user: int | None = None,
    user: Any = Depends(current_user),
    server: Any = Depends(get_server),
) -> dict[str, Any]:
    require_agent_owner_row(agent_id, user=user, as_user=as_user, server=server)
    assert server.app_runtime is not None
    package_ids = skill_package_ids_list(server.app_runtime.agent_registry.get_config(agent_id))
    assert server.services is not None
    store = _skill_package_store(server)
    locale = resolve_request_locale(request)
    packages: list[dict[str, Any]] = []
    for package_id in package_ids:
        package = store.repo.get(package_id)
        if package is None:
            continue
        packages.append(
            {
                "id": package.id,
                "name": package.name,
                "description": package.description,
                "skills": store.list_skill_summaries(package_id, locale=locale),
            }
        )
    return {"package_ids": package_ids, "packages": packages}


@router.put(
    "/agents/{agent_id}/skill-packages",
    summary="Replace global skill packages mounted on an agent",
)
async def replace_skill_package_mounts(
    agent_id: str,
    body: SkillPackageMountBody,
    request: Request,
    as_user: int | None = None,
    user: Any = Depends(current_user),
    server: Any = Depends(get_server),
) -> dict[str, list[str]]:
    require_agent_owner_row(agent_id, user=user, as_user=as_user, server=server)
    assert server.app_runtime is not None
    package_ids = skill_package_ids_list({"skill_package_ids": body.package_ids})
    store = _skill_package_store(server)
    locale = resolve_request_locale(request)
    for package_id in package_ids:
        package_row = store.repo.get(package_id)
        if package_row is None:
            raise HappyClawError.localized(ErrorCode.SKILL_PACKAGE_NOT_FOUND, locale)
        store.assert_can_view(package_row, user)
    await server.app_runtime.agent_registry.persist_skill_package_ids(agent_id, package_ids)
    return {"package_ids": package_ids}


@router.post(
    "/agents/{agent_id}/skill-packages/{package_id}/copy",
    summary="Copy package skills into an agent workspace",
)
async def copy_skill_package_to_workspace(
    agent_id: str,
    package_id: str,
    body: CopyPackageSkillsBody,
    request: Request,
    as_user: int | None = None,
    user: Any = Depends(require_permission("skill_packages")),
    server: Any = Depends(get_server),
) -> dict[str, list[str]]:
    ctx = await _ctx(agent_id, user=user, as_user=as_user, server=server)
    store = _skill_package_store(server)
    package_row = store.repo.get(package_id)
    if package_row is None:
        raise HappyClawError.localized(
            ErrorCode.SKILL_PACKAGE_NOT_FOUND,
            resolve_request_locale(request),
        )
    store.assert_can_copy(package_row, user)
    _assert_skill_package_group(server, user, package_row, resolve_request_locale(request))
    try:
        requested_slugs = list(
            dict.fromkeys(validate_skill_slug(slug) for slug in body.skill_slugs)
        )
        copied_identity_keys = set(requested_slugs)
        for slug in requested_slugs:
            copied_identity_keys.update(await _skill_disable_keys(ctx, slug))
        copied = await copy_package_skills_to_workspace(
            store=store,
            package_id=package_id,
            slugs=requested_slugs,
            workspace=ctx.workspace,
            overwrite=body.overwrite,
            copy_policy=normalize_copy_policy(package_row.copy_policy),
        )
    except SkillPackageError as exc:
        raise _skill_transfer_error(
            exc,
            locale=resolve_request_locale(request),
        ) from exc

    for slug in copied:
        copied_identity_keys.update(await _skill_disable_keys(ctx, slug))
    disabled = _disabled_set(ctx.config)
    if disabled.intersection(copied_identity_keys):
        disabled.difference_update(copied_identity_keys)
        await _persist_disabled(server, agent_id, disabled)
    if server.services is not None:
        server.services.audit_repo.write(
            actor=user.username,
            action="skill_package.copied",
            target=package_id,
            payload=",".join(copied)[:200],
        )
    return {"copied": copied}


@router.post(
    "/agents/{agent_id}/skills/{name}/push-to-package",
    summary="Copy a workspace skill into a global skill package",
)
async def push_workspace_skill_to_package(
    agent_id: str,
    name: str,
    body: PushSkillToPackageBody,
    request: Request,
    as_user: int | None = None,
    user: Any = Depends(require_permission("skill_packages")),
    server: Any = Depends(get_server),
) -> dict[str, str]:
    ctx = await _ctx(agent_id, user=user, as_user=as_user, server=server)
    store = _skill_package_store(server)
    row = store.repo.get(body.package_id)
    if row is None:
        raise HappyClawError.localized(
            ErrorCode.SKILL_PACKAGE_NOT_FOUND,
            resolve_request_locale(request),
        )
    store.assert_can_mutate(row, user)
    await _guard_package_only_skill_write(ctx.workspace, ctx.config, server, name, user)
    try:
        slug = await copy_workspace_skill_to_package(
            workspace=ctx.workspace,
            store=store,
            package_id=body.package_id,
            slug=name,
            overwrite=body.overwrite,
        )
    except SkillPackageError as exc:
        raise _skill_transfer_error(
            exc,
            locale=resolve_request_locale(request),
        ) from exc

    assert server.app_runtime is not None
    await server.app_runtime.agent_registry.refresh_agents_for_package(body.package_id)
    return {"package_id": body.package_id, "slug": slug}


@router.get("/agents/{agent_id}/skills/{name}")
async def get_skill(
    agent_id: str,
    name: str,
    request: Request,
    as_user: int | None = None,
    user: Any = Depends(current_user),
    server: Any = Depends(get_server),
) -> dict[str, Any]:
    ctx = await _ctx(
        agent_id,
        user=user,
        as_user=as_user,
        server=server,
        owner_only=False,
    )
    resolved = await _resolve_skill(ctx.workspace, name)
    if resolved is None:
        raise HappyClawError(ErrorCode.NOT_FOUND, f"skill {name!r} not found")
    manifest_path, kind, _body = resolved
    manifest = await _aread_text(ctx.workspace, manifest_path)
    assert manifest is not None
    meta, body = parse_frontmatter(manifest)
    disabled = _disabled_set(ctx.config)
    return {
        **_summary_dict(
            name,
            meta,
            enabled=name not in disabled,
            kind=kind,
            locale=resolve_request_locale(request),
        ),
        "frontmatter": meta,
        "body": body,
        "raw": manifest,
    }


@router.get(
    "/agents/{agent_id}/skills/{name}/export",
    summary="Download a workspace skill as a ZIP",
    description=(
        "Pack one self-built workspace skill (SKILL.md and sibling files) into a ZIP "
        "whose top-level folder is the skill slug. Built-in skills are not included. "
        "The archive matches the dashboard ZIP importer, so it can be imported onto "
        "another agent or into a skill package."
    ),
    response_class=Response,
    responses={200: {"content": {"application/zip": {}}}},
)
async def export_skill_zip(
    agent_id: str,
    name: str,
    request: Request,
    as_user: int | None = None,
    user: Any = Depends(require_permission("skills")),
    server: Any = Depends(get_server),
) -> Response:
    ctx = await _ctx(agent_id, user=user, as_user=as_user, server=server)
    locale = resolve_request_locale(request)
    try:
        files = await read_workspace_skill_files(ctx.workspace, name)
        safe_slug = validate_skill_slug(name)
        payload = await asyncio.to_thread(build_skill_zip, safe_slug, files)
    except SkillPackageError as exc:
        raise _skill_transfer_error(exc, locale=locale) from exc
    return Response(
        content=payload,
        media_type="application/zip",
        headers={"Content-Disposition": content_disposition(f"{safe_slug}.zip")},
    )


class ExportSkillsBody(BaseModel):
    slugs: list[str] = Field(min_length=1)


@router.post(
    "/agents/{agent_id}/skills/export",
    summary="Download workspace skills as one ZIP",
    description=(
        "Pack the selected workspace skills into one ZIP. Each skill is a top-level "
        "folder containing SKILL.md, which is the layout the dashboard ZIP importer "
        "already accepts."
    ),
    response_class=Response,
    responses={200: {"content": {"application/zip": {}}}},
)
async def export_skills_zip(
    agent_id: str,
    body: ExportSkillsBody,
    request: Request,
    as_user: int | None = None,
    user: Any = Depends(require_permission("skills")),
    server: Any = Depends(get_server),
) -> Response:
    ctx = await _ctx(agent_id, user=user, as_user=as_user, server=server)
    locale = resolve_request_locale(request)
    slugs = list(dict.fromkeys(body.slugs))
    try:
        packed: list[tuple[str, list[tuple[str, bytes]]]] = []
        for slug in slugs:
            files = await read_workspace_skill_files(ctx.workspace, slug)
            packed.append((validate_skill_slug(slug), files))
        payload = await asyncio.to_thread(build_skills_zip, packed)
    except SkillPackageError as exc:
        raise _skill_transfer_error(exc, locale=locale) from exc
    filename = f"{packed[0][0]}.zip" if len(packed) == 1 else "skills.zip"
    return Response(
        content=payload,
        media_type="application/zip",
        headers={"Content-Disposition": content_disposition(filename)},
    )
