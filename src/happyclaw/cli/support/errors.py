"""CLI error helpers."""

from __future__ import annotations

from typing import NoReturn

import click

from happyclaw.infra.errors import HappyClawError


def fail_happyclaw(exc: HappyClawError) -> NoReturn:
    click.echo(f"error: {exc.message}", err=True)
    raise SystemExit(1) from exc
