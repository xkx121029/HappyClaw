"""Per-source bundle fetchers and the public resolve/search entry points."""

from __future__ import annotations

import logging
import re
from typing import Any
from urllib.parse import urlparse

from . import http
from .github import _fetch_bundle_from_github_repo, _find_skill_bundle_via_raw
from .models import BundleResolveResult, HubSkillResult
from .normalize import (
    _bundle_has_content,
    _extract_version_hint,
    _flatten_tree,
    _norm_search_items,
    _normalize_bundle,
    _safe_fallback_name,
)
from .urlspec import (
    _extract_github_spec,
    _extract_skills_sh_spec,
    _extract_skillsmp_slug,
    _extract_skillsmp_spec,
    _is_http_url,
    _resolve_clawhub_slug,
)

logger = logging.getLogger(__name__)


def _fetch_bundle_from_skills_sh_url(
    bundle_url: str,
    requested_version: str,
) -> tuple[Any, str]:
    spec = _extract_skills_sh_spec(bundle_url)
    if spec is None:
        raise ValueError("Invalid skills.sh URL format")
    owner, repo, skill = spec
    return _fetch_bundle_from_github_repo(
        owner=owner,
        repo=repo,
        skill_hint=skill,
        requested_version=requested_version,
        display_name=skill,
        not_found_message=(
            "Could not find SKILL.md from skills.sh source. "
            "This skill may not expose SKILL.md in the repository."
        ),
        allow_empty_skill_hint=False,
    )


def _fetch_bundle_from_repo_and_skill_hint(
    *,
    owner: str,
    repo: str,
    skill_hint: str,
    requested_version: str,
) -> tuple[Any, str]:
    skill_name = skill_hint.split("/")[-1].strip() if skill_hint.strip() else repo
    return _fetch_bundle_from_github_repo(
        owner=owner,
        repo=repo,
        skill_hint=skill_hint,
        requested_version=requested_version,
        display_name=skill_name or repo,
        not_found_message="Could not find SKILL.md in source repository",
        allow_empty_skill_hint=True,
    )


def _fetch_bundle_from_github_url(
    bundle_url: str,
    requested_version: str,
) -> tuple[Any, str]:
    spec = _extract_github_spec(bundle_url)
    if spec is None:
        raise ValueError("Invalid GitHub URL format")
    owner, repo, branch_in_url, path_hint = spec
    path_hint = path_hint.strip("/")
    # If path points directly to SKILL.md, normalize to its parent directory.
    if path_hint.endswith("/SKILL.md"):
        path_hint = path_hint[: -len("/SKILL.md")]
    elif path_hint == "SKILL.md":
        path_hint = ""
    branch = requested_version.strip() or branch_in_url.strip()
    if (
        requested_version.strip() == ""
        and branch_in_url.strip()
        and "/skills/" in path_hint
        and not path_hint.startswith("skills/")
    ):
        extra_branch, skill_path = path_hint.split("/skills/", 1)
        if extra_branch.strip():
            branch = f"{branch_in_url.strip()}/{extra_branch.strip('/')}"
            path_hint = f"skills/{skill_path}"
    if (
        requested_version.strip() == ""
        and branch_in_url.strip()
        and path_hint
        and "/" in path_hint
        and _find_skill_bundle_via_raw(owner, repo, path_hint, branch) is None
    ):
        # GitHub tree URLs encode branch and path in one slash-delimited tail.
        # Try all split points to recover branch names like "feature/x".
        tail = [branch_in_url.strip(), *[p for p in path_hint.split("/") if p]]
        for split in range(len(tail), 0, -1):
            candidate_branch = "/".join(tail[:split]).strip("/")
            candidate_path = "/".join(tail[split:]).strip("/")
            if not candidate_branch:
                continue
            if (
                _find_skill_bundle_via_raw(
                    owner,
                    repo,
                    candidate_path,
                    candidate_branch,
                )
                is not None
            ):
                branch = candidate_branch
                path_hint = candidate_path
                break
    return _fetch_bundle_from_repo_and_skill_hint(
        owner=owner,
        repo=repo,
        skill_hint=path_hint,
        requested_version=branch,
    )


def _fetch_bundle_from_skillsmp_url(
    bundle_url: str,
    requested_version: str,
) -> tuple[Any, str]:
    spec = _extract_skillsmp_spec(bundle_url)
    if spec is None:
        raise ValueError("Invalid skillsmp URL format")
    owner, repo, skill_hint = spec
    return _fetch_bundle_from_repo_and_skill_hint(
        owner=owner,
        repo=repo,
        skill_hint=skill_hint,
        requested_version=requested_version,
    )


# pylint: disable-next=too-many-return-statements,too-many-branches
def _hydrate_clawhub_payload(
    data: Any,
    *,
    slug: str,
    requested_version: str,
) -> Any:
    """
    Convert ClawHub metadata responses into
    bundle-like payload with file contents.
    """
    if _bundle_has_content(data):
        return data
    if not isinstance(data, dict):
        return data
    skill = data.get("skill")
    if not isinstance(skill, dict):
        return data

    skill_slug = str(skill.get("slug") or slug or "").strip()
    if not skill_slug:
        return data

    version_data = data
    version_obj = data.get("version")
    if not isinstance(version_obj, dict) or not isinstance(
        version_obj.get("files"),
        list,
    ):
        version_hint = _extract_version_hint(data, requested_version)
        if not version_hint:
            return data
        base = http._hub_base_url()
        version_url = http._join_url(
            base,
            http._hub_version_path().format(slug=skill_slug, version=version_hint),
        )
        version_data = http._http_json_get(version_url)
        version_obj = version_data.get("version") if isinstance(version_data, dict) else None

    if not isinstance(version_obj, dict):
        return data
    files_meta = version_obj.get("files")
    if not isinstance(files_meta, list):
        return data

    version_str = str(
        version_obj.get("version") or requested_version or "",
    ).strip()
    base = http._hub_base_url()
    file_url = http._join_url(base, http._hub_file_path().format(slug=skill_slug))
    files: dict[str, str] = {}
    for item in files_meta:
        if not isinstance(item, dict):
            continue
        path = item.get("path")
        if not isinstance(path, str) or not path:
            continue
        params = {"path": path}
        if version_str:
            params["version"] = version_str
        try:
            files[path] = http._http_text_get(file_url, params=params)
        except Exception as e:
            logger.warning("Failed to fetch hub file %s: %s", path, e)

    if not files.get("SKILL.md"):
        return data

    return {
        "name": skill.get("displayName") or skill_slug,
        "files": files,
    }


def _fetch_bundle_from_clawhub_slug(
    slug: str,
    version: str,
) -> tuple[Any, str]:
    if not slug:
        raise ValueError("slug is required for clawhub install")
    base = http._hub_base_url()
    errors: list[str] = []
    candidates = [
        http._join_url(base, http._hub_detail_path().format(slug=slug)),
    ]
    data: Any | None = None
    source_url = ""
    for candidate in candidates:
        try:
            data = http._http_json_get(candidate)
            source_url = candidate
            break
        except Exception as e:
            errors.append(f"{candidate}: {e}")
    if data is None:
        raise RuntimeError(
            "Unable to fetch skill from hub endpoints: " + "; ".join(errors),
        )
    return (
        _hydrate_clawhub_payload(
            data,
            slug=slug,
            requested_version=version,
        ),
        source_url,
    )


def search_hub_skills(query: str, limit: int = 20) -> list[HubSkillResult]:
    base = http._hub_base_url()
    search_url = http._join_url(base, http._hub_search_path())
    data = http._http_json_get(search_url, {"q": query, "limit": limit})
    items = _norm_search_items(data)
    results: list[HubSkillResult] = []
    for item in items:
        slug = str(item.get("slug") or item.get("name") or "").strip()
        if not slug:
            continue
        results.append(
            HubSkillResult(
                slug=slug,
                name=str(
                    item.get("name") or item.get("displayName") or slug,
                ),
                description=str(
                    item.get("description") or item.get("summary") or "",
                ),
                version=str(item.get("version") or ""),
                source_url=str(item.get("url") or ""),
            ),
        )
    return results


def _skill_slug(name: str, fallback: str = "") -> str:
    raw = name.strip() or fallback.strip()
    slug = re.sub(r"[^a-zA-Z0-9_-]", "-", raw).strip("-_")
    return slug or "imported-skill"


def bundle_to_uploads(
    skill_slug: str,
    content: str,
    references: dict[str, Any],
    scripts: dict[str, Any],
    extra_files: dict[str, Any],
) -> list[tuple[str, bytes]]:
    """Build workspace-relative upload paths under ``skills/<slug>/``."""
    uploads: list[tuple[str, bytes]] = [
        (f"skills/{skill_slug}/SKILL.md", content.encode("utf-8")),
    ]
    rel_files: list[tuple[str, bytes]] = []
    if references:
        _flatten_tree(references, ["references"], rel_files)
    if scripts:
        _flatten_tree(scripts, ["scripts"], rel_files)
    if extra_files:
        _flatten_tree(extra_files, [], rel_files)
    for rel, data in rel_files:
        uploads.append((f"skills/{skill_slug}/{rel}", data))
    return uploads


def _fetch_bundle_data(
    bundle_url: str,
    *,
    version: str = "",
) -> tuple[Any, str]:
    source_url = bundle_url
    data: Any

    if not bundle_url or not _is_http_url(bundle_url):
        raise ValueError("bundle_url must be a valid http(s) URL")

    skills_spec = _extract_skills_sh_spec(bundle_url)
    if skills_spec is not None:
        data, source_url = _fetch_bundle_from_skills_sh_url(
            bundle_url,
            requested_version=version,
        )
    else:
        github_spec = _extract_github_spec(bundle_url)
        if github_spec is not None:
            data, source_url = _fetch_bundle_from_github_url(
                bundle_url,
                requested_version=version,
            )
        else:
            skillsmp_slug = _extract_skillsmp_slug(bundle_url)
            if skillsmp_slug:
                data, source_url = _fetch_bundle_from_skillsmp_url(
                    bundle_url,
                    requested_version=version,
                )
            else:
                clawhub_slug = _resolve_clawhub_slug(bundle_url)
                if clawhub_slug:
                    data, source_url = _fetch_bundle_from_clawhub_slug(
                        clawhub_slug,
                        version,
                    )
                else:
                    data = http._http_json_get(bundle_url)
    return data, source_url


def resolve_bundle_from_url(
    *,
    bundle_url: str,
    version: str | None = "",
) -> BundleResolveResult:
    """Fetch a remote skill bundle and return workspace upload payloads."""
    # Callers sometimes pass None for an omitted version; treat as "".
    resolved_version = (version or "").strip()
    data, source_url = _fetch_bundle_data(bundle_url, version=resolved_version)
    name, content, references, scripts, extra_files = _normalize_bundle(data)
    if not name:
        fallback = urlparse(bundle_url).path.strip("/").split("/")[-1]
        name = _safe_fallback_name(fallback)
    skill_slug = _skill_slug(name)
    uploads = bundle_to_uploads(skill_slug, content, references, scripts, extra_files)
    return BundleResolveResult(name=skill_slug, uploads=uploads, source_url=source_url)
