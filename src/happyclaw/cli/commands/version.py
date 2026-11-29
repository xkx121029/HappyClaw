"""happyclaw version command."""

from __future__ import annotations

import click


@click.command("version")
def version() -> None:
    """Show the installed happyclaw version."""
    try:
        from importlib.metadata import version as _v

        v = _v("happyclaw")
    except Exception:
        # 源码检视/未安装元数据时回退到包内版本号，避免输出 vunknown。
        from happyclaw import __version__

        v = __version__
    click.echo(f"happyclaw v{v}")
