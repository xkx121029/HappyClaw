"""GitHub-backed skill bundle fetching: raw, archive, and API discovery paths."""

from __future__ import annotations

import base64
import io
import logging
import re
import zipfile
from typing import Any
from urllib.error import HTTPError

from happyclaw.infra.skills.skill_packages import MAX_SKILL_FILES

from . import http
from .urlspec import (
    _github_api_url,
    _github_archive_url,
    _github_has_token,
    _github_raw_url,
)

logger = logging.getLogger(__name__)


def _try_http_text(url: str) -> str | None:
    try:
        return http._http_text_get(url)
    except HTTPError as e:
        if getattr(e, "code", 0) == 404:
            return None
        raise


def _branch_candidates(owner: str, repo: str, requested_version: str) -> list[str]:
    version = requested_version.strip()
    if version:
        return [version]
    branches: list[str] = []
    if _github_has_token():
        try:
            default_branch = _github_get_default_branch(owner, repo)
            if default_branch:
                branches.append(default_branch)
        except Exception as exc:
            logger.debug(
                "Failed to resolve default branch for %s/%s: %s",
                owner,
                repo,
                exc,
            )
    for candidate in ("main", "master"):
        if candidate not in branches:
            branches.append(candidate)
    return branches or ["main"]


def _skill_md_root_candidates(skill_hint: str) -> list[str]:
    skill = skill_hint.strip()
    if skill:
        if skill.startswith("skills/"):
            trimmed = skill[len("skills/") :].strip("/")
            candidates = [skill]
            if trimmed:
                candidates.append(trimmed)
            candidates.append("")
            return candidates
        return [
            _join_repo_path("skills", skill),
            skill,
            "",
        ]
    return [""]


def _find_skill_bundle_via_raw(
    owner: str,
    repo: str,
    skill_hint: str,
    requested_version: str,
) -> tuple[str, str, dict[str, str]] | None:
    """Resolve SKILL.md via raw.githubusercontent.com (no GitHub API quota)."""
    for branch in _branch_candidates(owner, repo, requested_version):
        for root in _skill_md_root_candidates(skill_hint):
            skill_md_path = _join_repo_path(root, "SKILL.md")
            raw_url = _github_raw_url(owner, repo, branch, skill_md_path)
            content = _try_http_text(raw_url)
            if content is None or not content.strip():
                continue
            files: dict[str, str] = {"SKILL.md": content}
            if _github_has_token():
                for subdir in ("references", "scripts"):
                    try:
                        files.update(
                            _github_collect_tree_files(
                                owner=owner,
                                repo=repo,
                                ref=branch,
                                root=root,
                                subdir=subdir,
                            ),
                        )
                    except HTTPError as e:
                        if getattr(e, "code", 0) != 404:
                            raise
            return branch, root, files
    return None


def _github_collect_archive_files(
    owner: str,
    repo: str,
    ref: str,
    root: str,
    *,
    max_files: int = MAX_SKILL_FILES,
) -> dict[str, str]:
    root_prefix = root.strip("/")
    payload = http._http_bytes_get(_github_archive_url(owner, repo, ref))
    files: dict[str, str] = {}
    with zipfile.ZipFile(io.BytesIO(payload)) as archive:
        for member in archive.infolist():
            if member.is_dir():
                continue
            path = member.filename.replace("\\", "/")
            if "/" not in path:
                continue
            rel_repo_path = path.split("/", 1)[1]
            if root_prefix:
                prefix = f"{root_prefix}/"
                if rel_repo_path == root_prefix:
                    continue
                if not rel_repo_path.startswith(prefix):
                    continue
                rel = rel_repo_path[len(prefix) :]
            else:
                rel = rel_repo_path
            if not rel:
                continue
            try:
                content = archive.read(member).decode("utf-8")
            except UnicodeDecodeError:
                logger.warning("Skip non-UTF8 file in GitHub archive: %s", rel_repo_path)
                continue
            files[rel] = content
            if len(files) > max_files:
                raise ValueError(
                    f"GitHub archive has too many files under selected path ({max_files} max)"
                )
    if "SKILL.md" not in files:
        raise ValueError("GitHub archive does not contain SKILL.md under selected path")
    return files


def _github_get_default_branch(owner: str, repo: str) -> str:
    repo_meta = http._http_json_get(_github_api_url(owner, repo, ""))
    if isinstance(repo_meta, dict):
        branch = repo_meta.get("default_branch")
        if isinstance(branch, str) and branch.strip():
            return branch.strip()
    return "main"


def _normalize_skill_key(text: str) -> str:
    return re.sub(r"[^a-z0-9]+", "-", text.lower()).strip("-")


def _github_list_skill_md_roots(
    owner: str,
    repo: str,
    ref: str,
) -> list[str]:
    tree_url = _github_api_url(owner, repo, f"git/trees/{ref}")
    data = http._http_json_get(tree_url, {"recursive": "1"})
    if not isinstance(data, dict):
        return []
    tree = data.get("tree")
    if not isinstance(tree, list):
        return []
    roots: list[str] = []
    for item in tree:
        if not isinstance(item, dict):
            continue
        path = item.get("path")
        if not isinstance(path, str):
            continue
        if path == "SKILL.md":
            roots.append("")
            continue
        if path.endswith("/SKILL.md"):
            roots.append(path[: -len("/SKILL.md")])
    # Keep order stable and unique
    seen: set[str] = set()
    unique: list[str] = []
    for root in roots:
        if root in seen:
            continue
        seen.add(root)
        unique.append(root)
    return unique


def _github_get_content_entry(
    owner: str,
    repo: str,
    path: str,
    ref: str,
) -> dict[str, Any]:
    content_url = _github_api_url(owner, repo, f"contents/{path}")
    data = http._http_json_get(content_url, {"ref": ref})
    if not isinstance(data, dict):
        raise ValueError(f"Unexpected GitHub response for path: {path}")
    return data


def _github_get_dir_entries(
    owner: str,
    repo: str,
    path: str,
    ref: str,
) -> list[dict[str, Any]]:
    content_url = _github_api_url(owner, repo, f"contents/{path}")
    data = http._http_json_get(content_url, {"ref": ref})
    if isinstance(data, list):
        return [x for x in data if isinstance(x, dict)]
    return []


def _github_read_file(entry: dict[str, Any]) -> str:
    download_url = entry.get("download_url")
    if isinstance(download_url, str) and download_url:
        return http._http_text_get(download_url)

    content = entry.get("content")
    if isinstance(content, str) and content:
        try:
            normalized = content.replace("\n", "")
            return base64.b64decode(normalized).decode("utf-8")
        except Exception:
            pass

    raise ValueError("Unable to read file content from GitHub entry")


def _join_repo_path(root: str, leaf: str) -> str:
    if not root:
        return leaf
    return f"{root.rstrip('/')}/{leaf.lstrip('/')}"


def _relative_from_root(full_path: str, root: str) -> str:
    if not root:
        return full_path.lstrip("/")
    prefix = f"{root.rstrip('/')}/"
    if full_path.startswith(prefix):
        return full_path[len(prefix) :]
    return full_path


def _github_collect_tree_files(
    owner: str,
    repo: str,
    ref: str,
    root: str,
    subdir: str,
    max_files: int = 200,
) -> dict[str, str]:
    files: dict[str, str] = {}
    pending = [_join_repo_path(root, subdir)]
    visited = 0
    while pending:
        current_dir = pending.pop()
        entries = _github_get_dir_entries(owner, repo, current_dir, ref)
        for entry in entries:
            entry_type = str(entry.get("type") or "")
            entry_path = str(entry.get("path") or "")
            if not entry_path:
                continue
            if entry_type == "dir":
                pending.append(entry_path)
                continue
            if entry_type != "file":
                continue
            rel = _relative_from_root(entry_path, root)
            if not (rel.startswith("references/") or rel.startswith("scripts/")):
                continue
            files[rel] = _github_read_file(entry)
            visited += 1
            if visited >= max_files:
                logger.warning(
                    "Hub file collection capped at %d files",
                    max_files,
                )
                return files
    return files


def _root_matches_skill_hint(
    leaf_norm: str,
    skill_norm: str,
    *,
    allow_empty_skill_hint: bool,
) -> bool:
    if not leaf_norm:
        return False
    if not skill_norm:
        return allow_empty_skill_hint
    return (
        leaf_norm == skill_norm
        or leaf_norm in skill_norm
        or skill_norm in leaf_norm
        or skill_norm.endswith(f"-{leaf_norm}")
    )


# pylint: disable-next=too-many-branches
def _github_api_discover_skill_md(
    owner: str,
    repo: str,
    skill_hint: str,
    requested_version: str,
    *,
    allow_empty_skill_hint: bool,
    not_found_message: str,
) -> tuple[str, str, dict[str, Any]]:
    branch_candidates = _branch_candidates(owner, repo, requested_version)
    skill = skill_hint.strip()
    skill_norm = _normalize_skill_key(skill)

    selected_root = ""
    skill_md_entry: dict[str, Any] | None = None
    branch = branch_candidates[0]

    for candidate_branch in branch_candidates:
        branch = candidate_branch
        for root in _skill_md_root_candidates(skill):
            skill_md_path = _join_repo_path(root, "SKILL.md")
            try:
                entry = _github_get_content_entry(
                    owner,
                    repo,
                    skill_md_path,
                    branch,
                )
            except HTTPError as e:
                if getattr(e, "code", 0) == 404:
                    continue
                raise
            if str(entry.get("type") or "") == "file":
                selected_root = root
                skill_md_entry = entry
                break
        if skill_md_entry is not None:
            break

    if skill_md_entry is None:
        for candidate_branch in branch_candidates:
            branch = candidate_branch
            for root in _github_list_skill_md_roots(owner, repo, branch):
                leaf = root.split("/")[-1] if root else root
                leaf_norm = _normalize_skill_key(leaf)
                if not _root_matches_skill_hint(
                    leaf_norm,
                    skill_norm,
                    allow_empty_skill_hint=allow_empty_skill_hint,
                ):
                    continue
                selected_root = root
                skill_md_path = _join_repo_path(root, "SKILL.md")
                try:
                    entry = _github_get_content_entry(
                        owner,
                        repo,
                        skill_md_path,
                        branch,
                    )
                except HTTPError:
                    continue
                if str(entry.get("type") or "") == "file":
                    skill_md_entry = entry
                    break
            if skill_md_entry is not None:
                break

    if skill_md_entry is None:
        raise ValueError(not_found_message)

    return branch, selected_root, skill_md_entry


def _fetch_bundle_from_github_repo(
    *,
    owner: str,
    repo: str,
    skill_hint: str,
    requested_version: str,
    display_name: str,
    not_found_message: str,
    allow_empty_skill_hint: bool,
) -> tuple[Any, str]:
    source_url = f"https://github.com/{owner}/{repo}"

    raw_bundle = _find_skill_bundle_via_raw(
        owner,
        repo,
        skill_hint,
        requested_version,
    )
    if raw_bundle is not None:
        branch, root, raw_files = raw_bundle
        try:
            archive_files = _github_collect_archive_files(owner, repo, branch, root)
            return {"name": display_name, "files": archive_files}, source_url
        except Exception as exc:
            logger.warning(
                "GitHub archive fetch failed for %s/%s@%s (%s), falling back to raw/API",
                owner,
                repo,
                branch,
                exc,
            )
        return {"name": display_name, "files": raw_files}, source_url

    if not _github_has_token():
        raise ValueError(
            "Could not fetch SKILL.md via raw GitHub URLs. "
            "Set GITHUB_TOKEN (or GH_TOKEN) to enable API-based discovery, "
            "then retry.",
        )

    branch, selected_root, skill_md_entry = _github_api_discover_skill_md(
        owner,
        repo,
        skill_hint,
        requested_version,
        allow_empty_skill_hint=allow_empty_skill_hint,
        not_found_message=not_found_message,
    )

    files: dict[str, str] = {"SKILL.md": _github_read_file(skill_md_entry)}
    for subdir in ("references", "scripts"):
        try:
            files.update(
                _github_collect_tree_files(
                    owner=owner,
                    repo=repo,
                    ref=branch,
                    root=selected_root,
                    subdir=subdir,
                ),
            )
        except HTTPError as e:
            if getattr(e, "code", 0) != 404:
                raise

    return {"name": display_name, "files": files}, source_url
