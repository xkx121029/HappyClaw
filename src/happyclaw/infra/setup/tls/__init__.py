"""TLS / Let's Encrypt certificate management.

Exports are resolved lazily via PEP 562.  This package used to import
``TlsManager`` eagerly, so touching any light submodule (``tls.listeners`` /
``tls.store`` on the default non-TLS boot path) also pulled the ACME /
cryptography import tree (~0.5k modules) before the socket was bound.

Direct submodule imports (``from happyclaw.infra.setup.tls.store import ...``)
are unaffected, and every public name below still resolves on attribute access.
"""

from __future__ import annotations

from importlib import import_module
from typing import Any

_SYMBOL_TO_MODULE: dict[str, str] = {
    "challenge_store": "challenge",
    "TlsManager": "manager",
    "resolve_tls_paths": "store",
}

__all__ = list(_SYMBOL_TO_MODULE)


def __getattr__(name: str) -> Any:
    module_name = _SYMBOL_TO_MODULE.get(name)
    if module_name is None:
        raise AttributeError(f"module {__name__!r} has no attribute {name!r}")
    module = import_module(f"{__name__}.{module_name}")
    value = getattr(module, name)
    globals()[name] = value  # cache so subsequent access is a plain dict hit
    return value


def __dir__() -> list[str]:
    return sorted(set(globals()) | set(__all__))
