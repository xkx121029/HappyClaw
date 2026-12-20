"""Audit helper for self-evolution actions.

Every automatic decision (apply, revert, merge, build, promote, pause) is
written to the shared ``audit_log`` so it shows up in Settings → Security next
to human actions.
"""

from __future__ import annotations

import json
import logging
from typing import Any

logger = logging.getLogger(__name__)


def record(
    server: Any,
    action: str,
    *,
    target: str | None = None,
    payload: dict[str, Any] | None = None,
) -> None:
    repo = getattr(getattr(server, "services", None), "audit_repo", None)
    if repo is None:
        return
    try:
        repo.write(
            actor="evolution",
            action=action,
            target=target,
            payload=json.dumps(payload, ensure_ascii=False) if payload else None,
        )
    except Exception:  # pragma: no cover - auditing must never break the caller
        logger.exception("evolution audit write failed: %s", action)


__all__ = ["record"]
