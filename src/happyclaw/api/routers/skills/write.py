"""Skills write endpoints: create, update, agent-to-agent copy, URL import, delete."""

from __future__ import annotations

import asyncio
import base64
import contextlib
import logging
from collections.abc import Sequence
from typing import Any

from fastapi import Depends, Request
from pydantic import BaseModel

from happyclaw.api.common.agent import require_agent_owner_row
from happyclaw.api.deps import get_server, require_permission
from happyclaw.api.routers.skills.base import router
from happyclaw.api.routers.skills.context import (
    _aoverwrite_text,
    _aread_text,
    _ctx,
    _guard_package_only_skill_write,
    _persist_disabled,
    _resolve_skill,
    _skill_disable_keys,
    _skill_transfer_error,
    _summary_dict,
)
from happyclaw.api.routers.skills.read import CopyWorkspaceSkillBody
from happyclaw.infra.agents.manager import (
    skills_disabled_set as _disabled_set,
)
from happyclaw.infra.errors import ErrorCode, HappyClawError
from happyclaw.infra.skills.skill_packages import (
    SkillPackageError,
    SkillPackageTooLarge,
    resolve_skill_package,
    skill_import_failure_reason,
    validate_skill_slug,
)
from happyclaw.infra.skills.skill_transfer import (
    copy_workspace_skill_to_workspace,
)
from happyclaw.infra.utils.frontmatter import parse_frontmatter
from happyclaw.infra.utils.locale import resolve_request_locale

# --- write endpoints --------------------------------------------------------

logger = logging.getLogger(__name__)


class SkillFilePart(BaseModel):
    path: str
    content_base64: str


class CreateSkillBody(BaseModel):
    name: str
    content: str = ""
    files: list[SkillFilePart] | None = None
    overwrite: bool = False


class UpdateSkillBody(BaseModel):
    content: str = ""
    files: list[SkillFilePart] | None = None


class ImportSkillBody(BaseModel):
    bundle_url: str
    version: str = ""
    enable: bool = True
    overwrite: bool = False


async def _write_skill_files(
    workspace: Any,
    skill_root: str,
    files: Sequence[tuple[str, bytes]],
) -> None:
    """Write skill files into a workspace, creating empty directories first."""
    dirs = [path for path, _content in files if path.endswith("/")]
    payload = [(path, content) for path, content in files if not path.endswith("/")]
    for path in dirs:
        await workspace.amkdir(f"{skill_root}/{path}".rstrip("/"))
    if payload:
        await workspace.aupload_many(
            [(f"{skill_root}/{path}", content) for path, content in payload]
        )


def _files_from_skill_body(
    *,
    content: str,
    files: list[SkillFilePart] | None,
) -> list[tuple[str, bytes]]:
    if files:
        decoded: list[tuple[str, bytes]] = []
        for part in files:
            try:
                decoded.append((part.path, base64.b64decode(part.content_base64, validate=True)))
            except Exception as exc:
                raise HappyClawError(
                    ErrorCode.SLASH_BAD_ARGS,
                    f"invalid base64 content for {part.path!r}",
                ) from exc
        return decoded
    if not content:
        raise HappyClawError(ErrorCode.SLASH_BAD_ARGS, "content or files is required")
    return [("SKILL.md", content.encode("utf-8"))]


@router.post("/agents/{agent_id}/skills", status_code=201)
async def create_skill(
    agent_id: str,
    body: CreateSkillBody,
    as_user: int | None = None,
    user: Any = Depends(require_permission("skills")),
    server: Any = Depends(get_server),
) -> dict[str, Any]:
    ctx = await _ctx(agent_id, user=user, as_user=as_user, server=server)
    try:
        name = validate_skill_slug(body.name)
        package = resolve_skill_package(
            slug=name,
            files=_files_from_skill_body(content=body.content, files=body.files),
            source="manual",
        )
    except SkillPackageTooLarge as exc:
        raise HappyClawError(ErrorCode.SLASH_BAD_ARGS, str(exc)) from exc
    except SkillPackageError:
        raise HappyClawError(ErrorCode.NOT_FOUND, "invalid skill name") from None
    await _guard_package_only_skill_write(ctx.workspace, ctx.config, server, name, user)
    # Conflict check must use SKILL.md — ZIP payloads often list siblings first,
    # and soft-delete only marks the manifest (leaving sibling files behind).
    existing = await _aread_text(ctx.workspace, f"skills/{name}/SKILL.md")
    if existing is not None:
        meta, _ = parse_frontmatter(existing)
        if not meta.get("removed") and not body.overwrite:
            raise HappyClawError(ErrorCode.SKILL_ALREADY_EXISTS, f"skill {name!r} already exists")
    with contextlib.suppress(Exception):
        await ctx.workspace.adelete(f"skills/{name}")
    await _write_skill_files(ctx.workspace, f"skills/{name}", package.files)
    # Reinstall after disable/delete must clear skills_disabled (ZIP create
    # always installs as enabled, matching URL import with enable=True).
    disabled = _disabled_set(ctx.config)
    if name in disabled:
        disabled.discard(name)
        await _persist_disabled(server, agent_id, disabled)
    skill_md = next(
        (content for path, content in package.files if path == "SKILL.md"),
        body.content.encode("utf-8"),
    )
    meta, _body = parse_frontmatter(skill_md.decode("utf-8", errors="replace"))
    return _summary_dict(name, meta, enabled=True, kind="workspace")


@router.put("/agents/{agent_id}/skills/{name}")
async def update_skill(
    agent_id: str,
    name: str,
    body: UpdateSkillBody,
    as_user: int | None = None,
    user: Any = Depends(require_permission("skills")),
    server: Any = Depends(get_server),
) -> dict[str, Any]:
    """Overwrite an installed workspace skill via BackendWorkspace only.

    A ``content``-only body (the dashboard editor edits SKILL.md) rewrites just
    the manifest in place - sibling files and directories are preserved. A
    ``files`` payload replaces the whole skill directory, matching
    create-with-overwrite / re-import semantics.
    """
    ctx = await _ctx(agent_id, user=user, as_user=as_user, server=server)
    try:
        slug = validate_skill_slug(name)
        package = resolve_skill_package(
            slug=slug,
            files=_files_from_skill_body(content=body.content, files=body.files),
            source="manual",
        )
    except SkillPackageTooLarge as exc:
        raise HappyClawError(ErrorCode.SLASH_BAD_ARGS, str(exc)) from exc
    except SkillPackageError:
        raise HappyClawError(ErrorCode.NOT_FOUND, "invalid skill name") from None

    await _guard_package_only_skill_write(ctx.workspace, ctx.config, server, slug, user)
    existing = await _aread_text(ctx.workspace, f"skills/{slug}/SKILL.md")
    if existing is None:
        raise HappyClawError(ErrorCode.NOT_FOUND, f"skill {slug!r} not found")
    meta_existing, _ = parse_frontmatter(existing)
    if meta_existing.get("removed"):
        raise HappyClawError(ErrorCode.NOT_FOUND, f"skill {slug!r} not found")

    # ``content``-only updates (the dashboard editor edits SKILL.md) must keep
    # the skill's sibling files and directories (README.md, references/, ...)
    # intact - deleting the whole directory here wiped imported ZIP skills down
    # to a lone SKILL.md. A full ``files`` payload still replaces the directory
    # wholesale, matching create-with-overwrite / re-import semantics. The
    # truthiness check mirrors ``_files_from_skill_body`` so an empty ``files``
    # list falls back to the content path on both sides.
    if body.files:
        with contextlib.suppress(Exception):
            await ctx.workspace.adelete(f"skills/{slug}")
    await _write_skill_files(ctx.workspace, f"skills/{slug}", package.files)
    skill_md = next(
        (content for path, content in package.files if path == "SKILL.md"),
        body.content.encode("utf-8"),
    )
    meta, _body = parse_frontmatter(skill_md.decode("utf-8", errors="replace"))
    disabled = _disabled_set(ctx.config)
    return _summary_dict(
        slug,
        meta,
        enabled=slug not in disabled,
        kind="workspace",
    )


class _AgentWorkspaceInstallTarget:
    """Install skills into an agent workspace (``skills/<slug>/``)."""

    def __init__(
        self,
        *,
        workspace: Any,
        config: dict[str, Any],
        server: Any,
        agent_id: str,
    ) -> None:
        self._workspace = workspace
        self._config = config
        self._server = server
        self._agent_id = agent_id

    async def skill_exists(self, slug: str) -> bool:
        return await _resolve_skill(self._workspace, slug) is not None

    async def write_files(self, slug: str, files: list[tuple[str, bytes]]) -> None:
        skill_root = f"skills/{slug}"
        with contextlib.suppress(Exception):
            await self._workspace.adelete(skill_root)
        await _write_skill_files(self._workspace, skill_root, files)

    async def after_install(self, slug: str, *, enable: bool | None = None) -> None:
        if not enable:
            return
        disabled = _disabled_set(self._config)
        disabled.discard(slug)
        await _persist_disabled(self._server, self._agent_id, disabled)


@router.post(
    "/agents/{agent_id}/skills/copy",
    status_code=201,
    summary="Copy a workspace skill from another agent",
)
async def copy_skill_from_agent(
    agent_id: str,
    body: CopyWorkspaceSkillBody,
    request: Request,
    as_user: int | None = None,
    user: Any = Depends(require_permission("skills")),
    server: Any = Depends(get_server),
) -> dict[str, Any]:
    dest = await _ctx(agent_id, user=user, as_user=as_user, server=server)
    require_agent_owner_row(body.source_agent_id, user=user, as_user=as_user, server=server)
    assert server.app_runtime is not None
    source = server.app_runtime.agent_registry.workspace_for_agent(body.source_agent_id)
    if source is None:
        raise HappyClawError(ErrorCode.NOT_FOUND, "source workspace not found")
    locale = resolve_request_locale(request)
    try:
        slug = validate_skill_slug(body.slug)
        copied_identity_keys = set(await _skill_disable_keys(dest, slug))
        copied = await copy_workspace_skill_to_workspace(
            source=source,
            destination=dest.workspace,
            slug=slug,
            overwrite=body.overwrite,
        )
    except SkillPackageError as exc:
        raise _skill_transfer_error(exc, locale=locale) from exc
    copied_identity_keys.update(await _skill_disable_keys(dest, copied))
    disabled = _disabled_set(dest.config)
    if disabled.intersection(copied_identity_keys):
        disabled.difference_update(copied_identity_keys)
        await _persist_disabled(server, agent_id, disabled)
    return {"slug": copied, "copied": True}


@router.post("/agents/{agent_id}/skills/import", status_code=201)
async def import_skill_from_url(
    agent_id: str,
    body: ImportSkillBody,
    request: Request,
    as_user: int | None = None,
    user: Any = Depends(require_permission("skills")),
    server: Any = Depends(get_server),
) -> dict[str, Any]:
    """Import a skill bundle from a supported external URL into the agent workspace."""
    from urllib.error import HTTPError, URLError

    from happyclaw.infra.skills.install import (  # noqa: PLC0415
        SkillAlreadyExistsError,
        commit_skill_install,
        resolve_url_import,
    )
    from happyclaw.infra.skills.skills_hub import is_supported_skill_url  # noqa: PLC0415

    locale = resolve_request_locale(request)
    bundle_url = body.bundle_url.strip()
    if not bundle_url:
        raise HappyClawError(ErrorCode.SLASH_BAD_ARGS, "bundle_url is required")
    if not is_supported_skill_url(bundle_url):
        raise HappyClawError.localized(ErrorCode.SKILL_IMPORT_UNSUPPORTED_URL, locale)

    ctx = await _ctx(agent_id, user=user, as_user=as_user, server=server)
    target = _AgentWorkspaceInstallTarget(
        workspace=ctx.workspace,
        config=ctx.config,
        server=server,
        agent_id=agent_id,
    )

    try:
        package = await asyncio.to_thread(
            resolve_url_import,
            bundle_url=bundle_url,
            version=body.version,
        )
        await _guard_package_only_skill_write(ctx.workspace, ctx.config, server, package.slug, user)
        await commit_skill_install(
            target,
            package,
            overwrite=body.overwrite,
            enable=body.enable,
        )
    except SkillAlreadyExistsError as exc:
        raise HappyClawError.localized(
            ErrorCode.SKILL_ALREADY_EXISTS,
            locale,
            name=exc.slug,
        ) from exc
    except SkillPackageError as exc:
        logger.warning("Skill package import failed: %s", exc)
        raise HappyClawError.localized(
            ErrorCode.SKILL_IMPORT_FAILED,
            locale,
            reason=skill_import_failure_reason(exc),
        ) from exc
    except ValueError as exc:
        logger.warning("Skill import arguments rejected: %s", exc)
        raise HappyClawError.localized(
            ErrorCode.SKILL_IMPORT_FAILED,
            locale,
            reason=skill_import_failure_reason(exc),
        ) from exc
    except RuntimeError as exc:
        logger.warning("Skill import runtime failure: %s", exc)
        raise HappyClawError.localized(
            ErrorCode.SKILL_IMPORT_FAILED,
            locale,
            reason=skill_import_failure_reason(exc),
        ) from exc
    except (HTTPError, URLError, TimeoutError, OSError) as exc:
        logger.warning("Skill bundle download failed: %s", exc)
        raise HappyClawError.localized(
            ErrorCode.SKILL_IMPORT_FAILED,
            locale,
            reason=skill_import_failure_reason(exc),
        ) from exc

    skill_md = next(
        (content for path, content in package.files if path == "SKILL.md"),
        b"",
    )
    meta, _body = parse_frontmatter(skill_md.decode("utf-8"))
    return _summary_dict(
        package.slug,
        meta,
        enabled=body.enable,
        kind="workspace",
    )


@router.delete("/agents/{agent_id}/skills/{name}", status_code=204)
async def delete_skill(
    agent_id: str,
    name: str,
    as_user: int | None = None,
    user: Any = Depends(require_permission("skills")),
    server: Any = Depends(get_server),
) -> None:
    """Soft-delete via marker — see module docstring for rationale."""
    ctx = await _ctx(agent_id, user=user, as_user=as_user, server=server)
    try:
        slug = validate_skill_slug(name)
    except SkillPackageError:
        raise HappyClawError(ErrorCode.NOT_FOUND, "invalid skill name") from None
    await _guard_package_only_skill_write(ctx.workspace, ctx.config, server, slug, user)
    resolved = await _resolve_skill(ctx.workspace, slug)
    if resolved is None:
        raise HappyClawError(ErrorCode.NOT_FOUND, f"skill {slug!r} not found")
    manifest_path, kind, _body = resolved
    if kind == "builtin":
        raise HappyClawError(ErrorCode.NOT_FOUND, f"builtin skill {name!r} cannot be deleted")
    target = manifest_path
    existing = await _aread_text(ctx.workspace, target)
    if existing is None:
        raise HappyClawError(ErrorCode.NOT_FOUND, f"skill {name!r} not found")
    err = await _aoverwrite_text(ctx.workspace, target, "---\nremoved: true\n---\n")
    if err:
        raise HappyClawError(ErrorCode.NOT_FOUND, f"cannot remove {target!r}: {err}")
