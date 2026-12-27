"""HappyClaw — self-hosted, single-user AI assistant workspace (one local owner, multiple agents)."""

from __future__ import annotations

import os as _os
import time as _time

# Captured before any heavy import so ``startup_timing`` can separate
# interpreter start-up from application work. Keep both lines at the top.
PROCESS_MONO_ORIGIN = _time.perf_counter()
PROCESS_EPOCH_ORIGIN = _time.time()


def _alias_legacy_env() -> None:
    """Keep pre-rename ``HAPPYCLAW_*`` env vars working as ``HAPPYCLAW_*`` aliases."""
    for key, value in list(_os.environ.items()):
        if key.startswith("HAPPYCLAW_"):
            _os.environ.setdefault("HAPPYCLAW_" + key[len("HAPPYCLAW_") :], value)


_alias_legacy_env()

from happyclaw.infra.utils.httpx_proxy import install_lazy_httpx_proxy_patch

__version__ = "1.0.3"

# httpx 0.28 treats NO_PROXY CIDR as an exact IP (see issue #1347). Register a
# one-shot import hook so the patch is applied the moment httpx first loads —
# every client still honors it, but CLI meta-commands and imports that never
# touch the network no longer pay httpx's ~1s import cost up front.
install_lazy_httpx_proxy_patch()
