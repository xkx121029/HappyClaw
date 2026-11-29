"""Zip safety limits and extraction for SkillHub packages."""

from __future__ import annotations

import zipfile
from pathlib import Path
from typing import Any

from happyclaw.infra.agents.experts.skillhub_market.errors import (
    SkillHubMarketError,
    SkillHubMarketErrorKind,
)
from happyclaw.infra.skills.skillhub_common import (
    HTTP_READ_CHUNK,
    MAX_ZIP_COMPRESSION_RATIO,
    MAX_ZIP_ENTRIES,
    MAX_ZIP_UNCOMPRESSED_BYTES,
)
from happyclaw.infra.utils.utf8_text import (
    InvalidSkillManifestEncodingError,
    coerce_utf8_text_bytes,
)

_MAX_ZIP_ENTRIES = MAX_ZIP_ENTRIES
_MAX_ZIP_UNCOMPRESSED_BYTES = MAX_ZIP_UNCOMPRESSED_BYTES
_MAX_ZIP_COMPRESSION_RATIO = MAX_ZIP_COMPRESSION_RATIO
_HTTP_READ_CHUNK = HTTP_READ_CHUNK


def _extract_zip(zip_bytes: bytes, target_dir: Path) -> None:
    import io

    with zipfile.ZipFile(io.BytesIO(zip_bytes)) as zf:
        _validate_zip(zf)
        for member in zf.infolist():
            if member.is_dir():
                continue
            dest = target_dir / member.filename
            dest.parent.mkdir(parents=True, exist_ok=True)
            with zf.open(member) as src:
                payload = _read_zip_member_limited(src, member)
                try:
                    payload = coerce_utf8_text_bytes(payload, path=member.filename)
                except InvalidSkillManifestEncodingError as exc:
                    raise SkillHubMarketError(
                        str(exc),
                        kind=SkillHubMarketErrorKind.PACKAGE_INVALID,
                    ) from exc
                dest.write_bytes(payload)


def _read_zip_member_limited(src: Any, member: zipfile.ZipInfo) -> bytes:
    remaining = member.file_size
    if remaining < 0 or remaining > _MAX_ZIP_UNCOMPRESSED_BYTES:
        raise SkillHubMarketError(
            f"zip entry too large: {member.filename}",
            kind=SkillHubMarketErrorKind.PACKAGE_TOO_LARGE,
        )
    chunks: list[bytes] = []
    total = 0
    while True:
        chunk = src.read(_HTTP_READ_CHUNK)
        if not chunk:
            break
        total += len(chunk)
        if total > remaining or total > _MAX_ZIP_UNCOMPRESSED_BYTES:
            raise SkillHubMarketError(
                f"zip entry too large: {member.filename}",
                kind=SkillHubMarketErrorKind.PACKAGE_TOO_LARGE,
            )
        chunks.append(chunk)
    return b"".join(chunks)


def _validate_zip(zf: zipfile.ZipFile) -> None:
    infos = zf.infolist()
    if len(infos) > _MAX_ZIP_ENTRIES:
        raise SkillHubMarketError(
            "zip has too many entries",
            kind=SkillHubMarketErrorKind.PACKAGE_TOO_LARGE,
        )
    total_uncompressed = 0
    for member in infos:
        path = Path(member.filename)
        if path.is_absolute() or ".." in path.parts:
            raise SkillHubMarketError(
                f"unsafe zip path entry: {member.filename}",
                kind=SkillHubMarketErrorKind.PACKAGE_INVALID,
            )
        if member.file_size < 0:
            raise SkillHubMarketError(
                f"invalid zip entry size: {member.filename}",
                kind=SkillHubMarketErrorKind.PACKAGE_INVALID,
            )
        total_uncompressed += member.file_size
        if total_uncompressed > _MAX_ZIP_UNCOMPRESSED_BYTES:
            raise SkillHubMarketError(
                "zip uncompressed size exceeds limit",
                kind=SkillHubMarketErrorKind.PACKAGE_TOO_LARGE,
            )
        compressed = member.compress_size or 0
        if (
            compressed > 0
            and member.file_size / compressed > _MAX_ZIP_COMPRESSION_RATIO
            and member.file_size > 1024 * 1024
        ):
            raise SkillHubMarketError(
                f"zip compression ratio too high: {member.filename}",
                kind=SkillHubMarketErrorKind.PACKAGE_TOO_LARGE,
            )
