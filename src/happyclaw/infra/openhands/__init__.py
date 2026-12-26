"""OpenHands agent engine integration for the HappyClaw backend.

This package exposes OpenHands' autonomous coding-agent capability as a
backend service without making the heavy SDK a hard dependency of the main
server:

- The SDK is invoked in a dedicated isolated interpreter (managed by
  ``tools/agentic/bootstrap.py``), so Python version / dependency conflicts
  with HappyClaw's own venv cannot break server startup.
- ``OpenHandsEngine`` is import-safe and lazily resolves the runtime; when the
  SDK runtime is absent it reports ``available=False`` with an actionable
  install hint instead of raising.
"""

from happyclaw.infra.openhands.engine import (
    OpenHandsEngine,
    OpenHandsError,
    OpenHandsRunResult,
    OpenHandsStatus,
)

__all__ = [
    "OpenHandsEngine",
    "OpenHandsError",
    "OpenHandsRunResult",
    "OpenHandsStatus",
]
