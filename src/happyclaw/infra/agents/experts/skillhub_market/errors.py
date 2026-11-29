"""SkillHub market error kinds and skillset slug validation."""

from __future__ import annotations

import re
from enum import StrEnum

_SLUG_RE = re.compile(r"^[A-Za-z0-9_.-]+$")


class SkillHubMarketErrorKind(StrEnum):
    NOT_FOUND = "not_found"
    INVALID_SLUG = "invalid_slug"
    UPSTREAM_TIMEOUT = "upstream_timeout"
    UPSTREAM_BAD_PAYLOAD = "upstream_bad_payload"
    PACKAGE_INVALID = "package_invalid"
    PACKAGE_TOO_LARGE = "package_too_large"
    UPSTREAM_FAILED = "upstream_failed"
    SSL_ERROR = "ssl_error"


class SkillHubMarketError(RuntimeError):
    """Raised when SkillHub marketplace fetch/install fails."""

    def __init__(
        self,
        message: str,
        *,
        kind: SkillHubMarketErrorKind = SkillHubMarketErrorKind.UPSTREAM_FAILED,
    ) -> None:
        super().__init__(message)
        self.kind = kind


def validate_skillset_slug(slug: str) -> str:
    trimmed = slug.strip()
    if not trimmed or not _SLUG_RE.fullmatch(trimmed):
        raise SkillHubMarketError(
            "invalid skillset slug",
            kind=SkillHubMarketErrorKind.INVALID_SLUG,
        )
    return trimmed
