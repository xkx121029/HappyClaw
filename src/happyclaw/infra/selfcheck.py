"""Startup self-check service.

Produces a human-readable Chinese summary of the runtime environment so the
user can tell at a glance whether the service is healthy: database, home
directory, configured model providers (credentials masked), and free disk
space.  Exposed at ``GET /api/health/selfcheck``.
"""

from __future__ import annotations

import shutil
import sqlite3
from dataclasses import dataclass, field
from pathlib import Path
from typing import TYPE_CHECKING, Any

if TYPE_CHECKING:
    from happyclaw.infra.db.pool import DatabasePool
    from happyclaw.infra.utils.paths import PathLayout


@dataclass(slots=True)
class SelfCheckItem:
    name: str
    ok: bool
    detail: str = ""


@dataclass(slots=True)
class SelfCheckReport:
    ok: bool
    items: list[SelfCheckItem] = field(default_factory=list)

    def to_dict(self) -> dict[str, Any]:
        return {
            "ok": self.ok,
            "items": [{"name": i.name, "ok": i.ok, "detail": i.detail} for i in self.items],
            "summary": self.summary,
        }

    @property
    def summary(self) -> str:
        passed = sum(1 for i in self.items if i.ok)
        total = len(self.items)
        failed = [i.name for i in self.items if not i.ok]
        if not failed:
            return f"启动自检通过（{passed}/{total}）"
        return f"启动自检 {passed}/{total} 通过，异常项：{', '.join(failed)}"


# 超过这个体积就跳过完整性扫描：quick_check 要逐页读取，大库会把自检拖到秒级。
_INTEGRITY_SCAN_LIMIT_BYTES = 512 * 1024 * 1024


def _format_size(size: int) -> str:
    if size < 1024 * 1024:
        return f"{size / 1024:.0f} KB"
    return f"{size / (1024**2):.1f} MB"


def _mask_secret(value: str | None) -> str:
    if not value:
        return "未配置"
    if len(value) <= 8:
        return value[:2] + "***"
    return value[:4] + "***" + value[-4:]


class StartupSelfCheck:
    """Run a series of non-destructive checks and report in Chinese."""

    def __init__(
        self,
        *,
        paths: "PathLayout",
        db_pool: "DatabasePool",
        providers_provider: Any,
    ) -> None:
        self._paths = paths
        self._pool = db_pool
        self._providers = providers_provider

    def run(self) -> SelfCheckReport:
        items: list[SelfCheckItem] = []
        items.append(self._check_database())
        items.append(self._check_database_integrity())
        items.append(self._check_home_dir())
        items.append(self._check_backup_dir())
        items.append(self._check_model_providers())
        items.append(self._check_disk_space())
        return SelfCheckReport(ok=all(i.ok for i in items), items=items)

    # -- checks -----------------------------------------------------------

    def _check_database(self) -> SelfCheckItem:
        try:
            with self._pool.connect() as conn:
                conn.execute("SELECT 1")
            return SelfCheckItem(name="数据库", ok=True, detail="连接正常")
        except Exception as exc:
            return SelfCheckItem(
                name="数据库",
                ok=False,
                detail=f"连接失败：{type(exc).__name__}: {exc}",
            )

    def _check_database_integrity(self) -> SelfCheckItem:
        """Read-only probe of the SQLite file; a broken file gets a Chinese hint."""
        db_file = Path(self._paths.db)
        if not db_file.exists():
            return SelfCheckItem(
                name="数据库完整性",
                ok=True,
                detail="数据库文件尚未创建（首次启动）",
            )
        size = db_file.stat().st_size
        if size > _INTEGRITY_SCAN_LIMIT_BYTES:
            return SelfCheckItem(
                name="数据库完整性",
                ok=True,
                detail=f"跳过扫描：{db_file} 已 {size / (1024**3):.1f} GB",
            )
        try:
            # The connection pool already holds this file; only a PRAGMA runs here,
            # nothing is written.
            conn = sqlite3.connect(str(db_file), timeout=5)
            try:
                rows = conn.execute("PRAGMA quick_check").fetchall()
            finally:
                conn.close()
        except sqlite3.Error as exc:
            return SelfCheckItem(
                name="数据库完整性",
                ok=False,
                detail=f"无法检查：{type(exc).__name__}: {exc}（文件：{db_file}）",
            )
        problems = [str(row[0]) for row in rows if str(row[0]).lower() != "ok"]
        if problems:
            return SelfCheckItem(
                name="数据库完整性",
                ok=False,
                detail=(
                    f"检测到 {len(problems)} 处损坏：{problems[0]}（文件：{db_file}）。"
                    "建议先从最近一次备份恢复；如要自行修复，先复制该文件再操作。"
                ),
            )
        return SelfCheckItem(
            name="数据库完整性",
            ok=True,
            detail=f"quick_check 通过（{_format_size(size)}）",
        )

    def _check_home_dir(self) -> SelfCheckItem:
        home = Path(self._paths.root)
        if home.is_dir():
            return SelfCheckItem(name="主目录", ok=True, detail=str(home))
        return SelfCheckItem(name="主目录", ok=False, detail=f"目录不存在：{home}")

    def _check_backup_dir(self) -> SelfCheckItem:
        backups = Path(self._paths.backups_dir)
        if backups.is_dir():
            count = len(list(backups.glob("*.tar.gz")))
            return SelfCheckItem(
                name="备份目录",
                ok=True,
                detail=f"{backups}（{count} 个备份）",
            )
        return SelfCheckItem(name="备份目录", ok=False, detail=f"目录不存在：{backups}")

    def _check_model_providers(self) -> SelfCheckItem:
        try:
            rows = list(self._providers.list_all())
        except Exception as exc:
            return SelfCheckItem(
                name="模型配置",
                ok=False,
                detail=f"读取失败：{type(exc).__name__}: {exc}",
            )
        if not rows:
            return SelfCheckItem(name="模型配置", ok=False, detail="未配置任何模型")
        names = []
        for row in rows:
            api_key = getattr(row, "api_key", None) or getattr(row, "credentials", None)
            names.append(
                f"{getattr(row, 'name', getattr(row, 'provider_id', '?'))}"
                f"（密钥：{_mask_secret(api_key)}）"
            )
        return SelfCheckItem(
            name="模型配置",
            ok=True,
            detail=f"{len(rows)} 个：" + "；".join(names),
        )

    def _check_disk_space(self) -> SelfCheckItem:
        home = Path(self._paths.root)
        try:
            usage = shutil.disk_usage(home)
            free_gb = usage.free / (1024**3)
            if free_gb < 1:
                return SelfCheckItem(
                    name="磁盘空间",
                    ok=False,
                    detail=f"剩余 {free_gb:.1f} GB，不足 1 GB",
                )
            return SelfCheckItem(
                name="磁盘空间",
                ok=True,
                detail=f"剩余 {free_gb:.1f} GB（共 {usage.total / (1024**3):.1f} GB）",
            )
        except Exception as exc:
            return SelfCheckItem(
                name="磁盘空间",
                ok=False,
                detail=f"检测失败：{type(exc).__name__}: {exc}",
            )


__all__ = ["SelfCheckItem", "SelfCheckReport", "StartupSelfCheck"]
