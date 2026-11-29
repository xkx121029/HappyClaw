"""SkillHub skillset install: package download, validation, expert cache write."""

from __future__ import annotations

import json
import os
import shutil
import threading
import time
import zipfile
from pathlib import Path
from typing import TYPE_CHECKING, Any

from happyclaw.infra.agents.experts.skillhub_market.errors import (
    SkillHubMarketError,
    SkillHubMarketErrorKind,
    validate_skillset_slug,
)
from happyclaw.infra.agents.experts.skillhub_market.http import _download_skillset_package
from happyclaw.infra.agents.experts.skillhub_market.listing import fetch_skillset
from happyclaw.infra.agents.experts.skillhub_market.template import (
    _expert_manifest,
    _expert_soul,
)
from happyclaw.infra.agents.experts.skillhub_market.zipio import _validate_zip

if TYPE_CHECKING:
    from happyclaw.infra.agents.experts.skillhub_market.models import SkillHubSkillset

_install_locks_guard = threading.Lock()
_install_locks: dict[str, threading.Lock] = {}


def _install_lock_for(slug: str) -> threading.Lock:
    with _install_locks_guard:
        lock = _install_locks.get(slug)
        if lock is None:
            lock = threading.Lock()
            _install_locks[slug] = lock
        return lock


def install_skillset_template(*, slug: str, cache_root: Path) -> SkillHubSkillset:
    """Download a SkillHub skillset and cache it as an ExpertCatalog directory."""
    safe_slug = validate_skillset_slug(slug)
    with _install_lock_for(safe_slug):
        return _install_skillset_template_locked(slug=safe_slug, cache_root=cache_root)


def skill_slugs_for_skillset(item: SkillHubSkillset) -> list[str]:
    """Return a skillset's skills, using its download manifest when needed."""
    if item.skill_slugs:
        return list(item.skill_slugs)
    package = _download_skillset_package(item.slug)
    manifest, _prompt = _parse_skillset_package(
        package,
        skillset_slug=item.slug,
        fallback_content=item.content,
    )
    skill_slugs = _manifest_skill_slugs(manifest)
    if not skill_slugs:
        raise SkillHubMarketError(
            f"SkillHub skillset {item.slug!r} has no skills",
            kind=SkillHubMarketErrorKind.PACKAGE_INVALID,
        )
    return skill_slugs


def _install_skillset_template_locked(*, slug: str, cache_root: Path) -> SkillHubSkillset:
    item = fetch_skillset(slug)
    package = _download_skillset_package(item.slug)
    try:
        manifest, prompt = _parse_skillset_package(
            package,
            skillset_slug=item.slug,
            fallback_content=item.content,
        )
    except SkillHubMarketError:
        raise
    except zipfile.BadZipFile as exc:
        raise SkillHubMarketError(
            "SkillHub skillset package is not a valid zip",
            kind=SkillHubMarketErrorKind.PACKAGE_INVALID,
        ) from exc
    skill_slugs = _manifest_skill_slugs(manifest) or list(item.skill_slugs)
    if not skill_slugs:
        raise SkillHubMarketError(
            f"SkillHub skillset {item.slug!r} has no skills",
            kind=SkillHubMarketErrorKind.PACKAGE_INVALID,
        )

    cache_root.mkdir(parents=True, exist_ok=True)
    staging = cache_root / f".tmp-{item.expert_id}-{os.getpid()}-{time.time_ns()}"
    try:
        _write_expert_template(
            expert_dir=staging,
            item=item,
            skill_slugs=skill_slugs,
            skillset_prompt=prompt,
        )
        for skill_slug in skill_slugs:
            _download_skill_into_template(
                skill_slug=skill_slug,
                expert_dir=staging,
            )
        _replace_dir(staging, cache_root / item.expert_id)
    finally:
        if staging.exists():
            shutil.rmtree(staging, ignore_errors=True)
    return item


def _replace_dir(src: Path, dest: Path) -> None:
    """Atomically replace ``dest`` with ``src`` on the same filesystem."""
    dest.parent.mkdir(parents=True, exist_ok=True)
    backup: Path | None = None
    if dest.exists():
        backup = dest.with_name(f".{dest.name}.old-{os.getpid()}-{time.time_ns()}")
        dest.rename(backup)
    try:
        src.rename(dest)
    except Exception:
        if backup is not None and backup.exists() and not dest.exists():
            backup.rename(dest)
        raise
    if backup is not None:
        shutil.rmtree(backup, ignore_errors=True)


def _parse_skillset_package(
    zip_bytes: bytes,
    *,
    skillset_slug: str,
    fallback_content: str,
) -> tuple[dict[str, Any], str]:
    try:
        import io

        with zipfile.ZipFile(io.BytesIO(zip_bytes)) as zf:
            _validate_zip(zf)
            manifest = json.loads(zf.read("manifest.json").decode("utf-8"))
            prompt = ""
            zip_names = zf.namelist()
            skillset_files = [
                n for n in zip_names if n.startswith("skillsets/") and n.endswith(".md")
            ]
            if skillset_files:
                preferred = f"skillsets/{skillset_slug}.md"
                selected = preferred if preferred in zip_names else skillset_files[0]
                prompt = zf.read(selected).decode("utf-8")
            elif "identify.md" in zip_names:
                prompt = zf.read("identify.md").decode("utf-8")
            elif fallback_content:
                prompt = fallback_content
    except SkillHubMarketError:
        raise
    except KeyError as exc:
        raise SkillHubMarketError(
            "SkillHub skillset package missing manifest.json",
            kind=SkillHubMarketErrorKind.PACKAGE_INVALID,
        ) from exc
    except zipfile.BadZipFile as exc:
        raise SkillHubMarketError(
            "SkillHub skillset package is not a valid zip",
            kind=SkillHubMarketErrorKind.PACKAGE_INVALID,
        ) from exc
    except (UnicodeDecodeError, json.JSONDecodeError, ValueError) as exc:
        raise SkillHubMarketError(
            "Failed to parse SkillHub skillset package",
            kind=SkillHubMarketErrorKind.PACKAGE_INVALID,
        ) from exc
    if not isinstance(manifest, dict):
        raise SkillHubMarketError(
            "SkillHub skillset manifest is invalid",
            kind=SkillHubMarketErrorKind.PACKAGE_INVALID,
        )
    if not prompt.strip():
        raise SkillHubMarketError(
            "SkillHub skillset package missing workflow prompt",
            kind=SkillHubMarketErrorKind.PACKAGE_INVALID,
        )
    return manifest, _dedupe_frontmatter(prompt)


def _manifest_skill_slugs(manifest: dict[str, Any]) -> list[str]:
    raw = manifest.get("skillSlugs")
    if isinstance(raw, list):
        return [str(s).strip() for s in raw if str(s).strip()]
    skillsets = manifest.get("skillSets")
    if not isinstance(skillsets, list):
        return []
    out: list[str] = []
    for item in skillsets:
        if not isinstance(item, dict):
            continue
        slugs = item.get("skillSlugs")
        if isinstance(slugs, list):
            out.extend(str(s).strip() for s in slugs if str(s).strip())
    seen: set[str] = set()
    deduped: list[str] = []
    for slug in out:
        if slug in seen:
            continue
        seen.add(slug)
        deduped.append(slug)
    return deduped


def _write_expert_template(
    *,
    expert_dir: Path,
    item: SkillHubSkillset,
    skill_slugs: list[str],
    skillset_prompt: str,
) -> None:
    expert_dir.mkdir(parents=True, exist_ok=True)
    (expert_dir / "manifest.json").write_text(
        json.dumps(
            _expert_manifest(item, skill_slugs, skillset_prompt=skillset_prompt),
            ensure_ascii=False,
            indent=2,
        ),
        encoding="utf-8",
    )
    (expert_dir / "SOUL.md").write_text(_expert_soul(item, skill_slugs), encoding="utf-8")
    skillset_dir = expert_dir / "skills" / item.slug
    skillset_dir.mkdir(parents=True, exist_ok=True)
    (skillset_dir / "SKILL.md").write_text(skillset_prompt, encoding="utf-8")


def _download_skill_into_template(*, skill_slug: str, expert_dir: Path) -> None:
    """Fetch one skill package via the shared ``skills.skillhub_market`` client."""
    validate_skillset_slug(skill_slug)
    from happyclaw.infra.skills.skillhub_market import (  # noqa: PLC0415
        SkillHubMarketError as SkillDownloadError,
    )
    from happyclaw.infra.skills.skillhub_market import (
        SkillHubMarketTimeout,
        SkillHubPackageError,
        SkillHubPackageTooLarge,
        download_skillhub_package_files,
    )

    target_dir = expert_dir / "skills" / skill_slug
    target_dir.mkdir(parents=True, exist_ok=True)
    try:
        files = download_skillhub_package_files(skill_slug)
    except SkillHubMarketTimeout as exc:
        raise SkillHubMarketError(
            str(exc),
            kind=SkillHubMarketErrorKind.UPSTREAM_TIMEOUT,
        ) from exc
    except SkillHubPackageTooLarge as exc:
        raise SkillHubMarketError(
            str(exc),
            kind=SkillHubMarketErrorKind.PACKAGE_TOO_LARGE,
        ) from exc
    except SkillHubPackageError as exc:
        raise SkillHubMarketError(
            str(exc),
            kind=SkillHubMarketErrorKind.PACKAGE_INVALID,
        ) from exc
    except SkillDownloadError as exc:
        raise SkillHubMarketError(
            str(exc),
            kind=SkillHubMarketErrorKind.UPSTREAM_FAILED,
        ) from exc

    for rel, payload in files:
        dest = target_dir / rel
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(payload)


def _dedupe_frontmatter(text: str) -> str:
    """Remove a repeated leading YAML frontmatter block if SkillHub duplicated it."""
    if not text.startswith("---\n"):
        return text
    end = text.find("\n---", 4)
    if end == -1:
        return text
    block = text[: end + 4]
    rest = text[end + 4 :].lstrip("\n")
    if rest.startswith(block):
        return f"{block}\n\n{rest[len(block) :].lstrip()}"
    return text
