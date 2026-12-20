"""OpenID Connect single sign-on helpers.

Re-exports are lazy (PEP 562): importing ``SsoService`` eagerly used to drag
``sso.service`` (and through it the users/argon2 stack) into every boot path
that only needed a lightweight submodule such as ``sso.crypto``. Consumers
import the concrete submodules directly; the re-export stays available on
first attribute access.
"""

from __future__ import annotations

from typing import TYPE_CHECKING, Any

if TYPE_CHECKING:
    from happyclaw.infra.auth.sso.service import SsoService

__all__ = ["SsoService"]


def __getattr__(name: str) -> Any:
    if name != "SsoService":
        raise AttributeError(f"module {__name__!r} has no attribute {name!r}")
    from happyclaw.infra.auth.sso.service import SsoService as _SsoService  # noqa: PLC0415

    return _SsoService


def __dir__() -> list[str]:
    return sorted(set(globals()) | set(__all__))
