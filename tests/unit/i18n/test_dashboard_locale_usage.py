"""Dashboard source must not reference locale keys that no longer exist.

单人化清理会删掉死文案；若代码里还留着 ``t("adminUsers.xxx")``，i18next 没有
``parseMissingKeyHandler``，界面会直接显示原始 key。这个用例扫描静态 key 引用，
把「删了文案但没删调用」当场标红。
"""

from __future__ import annotations

import json
import re
from pathlib import Path
from typing import Any

# t("a.b") / i18n.t('a.b') / translate("a.b")；动态拼接（模板字符串）不参与扫描。
_KEY_CALL = re.compile(
    r"""\b(?:t|translate|i18n\.t)\(\s*["']([A-Za-z0-9_\-]+(?:\.[A-Za-z0-9_\-]+)+)["']"""
)

# labelKey: "a.b" 这类声明式引用（头像预设、图标名等）不经过 t()，
# 只扫带点的绝对键：``labelKey: "anthropic"`` 是调用方自己加前缀的相对键。
_KEY_LITERAL = re.compile(
    r"""(?:labelKey|titleKey|descriptionKey|hintKey|placeholderKey|textKey)\s*[:=]"""
    r"""[^;\n]*?["']([A-Za-z0-9_\-]+(?:\.[A-Za-z0-9_\-]+)+)["']"""
)

# 这两组词条来自后端 /api/i18n 的运行时注入（工具名、技能名），不在打包 JSON 里。
_RUNTIME_HYDRATED_PREFIXES = ("tools.", "skills.")

# 整页已随单人化下线、未挂任何路由（旧书签由 App.tsx 重定向到 /chat），
# 但文件按「不删文件」约束保留。它们引用的文案已清理，不参与本用例。
_DETACHED_PAGES = ("pages/Login", "pages/Invite")


def _leaf_keys(obj: Any, prefix: str = "") -> set[str]:
    keys: set[str] = set()
    if isinstance(obj, dict):
        for name, value in obj.items():
            path = f"{prefix}.{name}" if prefix else str(name)
            if isinstance(value, dict):
                keys |= _leaf_keys(value, path)
            else:
                keys.add(path)
    return keys


def _source_files(dashboard: Path) -> list[Path]:
    files: list[Path] = []
    for path in dashboard.rglob("*"):
        if path.suffix not in {".ts", ".tsx"}:
            continue
        if path.name.endswith(".test.ts") or path.name.endswith(".test.tsx"):
            continue
        if "locales" in path.parts or "node_modules" in path.parts:
            continue
        rel = path.relative_to(dashboard).as_posix()
        if rel.startswith(_DETACHED_PAGES):
            continue
        files.append(path)
    return files


def _available_keys(repo: Path) -> set[str]:
    dashboard = repo / "dashboard" / "src"
    zh = _leaf_keys(json.loads((dashboard / "locales/zh.json").read_text(encoding="utf-8")))
    en = _leaf_keys(json.loads((dashboard / "locales/en.json").read_text(encoding="utf-8")))
    return zh | en


def _missing_for(repo: Path, pattern: re.Pattern[str]) -> dict[str, list[str]]:
    dashboard = repo / "dashboard" / "src"
    available = _available_keys(repo)

    missing: dict[str, list[str]] = {}
    for path in _source_files(dashboard):
        text = path.read_text(encoding="utf-8", errors="ignore")
        for match in pattern.finditer(text):
            key = match.group(1)
            if key.startswith(_RUNTIME_HYDRATED_PREFIXES):
                continue
            if key in available:
                continue
            line = text.count("\n", 0, match.start()) + 1
            rel = path.relative_to(repo).as_posix()
            missing.setdefault(key, []).append(f"{rel}:{line}")
    return missing


def _assert_no_missing(missing: dict[str, list[str]], what: str) -> None:
    detail = "\n".join(
        f"- {key}  <- {', '.join(where)}" for key, where in sorted(missing.items())
    )
    assert not missing, f"以下文案键在代码中仍被引用（{what}），但 zh/en 文案已删除：\n{detail}"


def test_dashboard_static_keys_exist_in_locales() -> None:
    repo = Path(__file__).resolve().parents[3]
    _assert_no_missing(_missing_for(repo, _KEY_CALL), "t() 调用")


def test_dashboard_declared_key_literals_exist_in_locales() -> None:
    """``labelKey: "avatarPicker.iconLabels.user"`` 这类不走 t() 的引用同样要能解析。

    多人账号清理时按 ``t("…")`` 搜索判定「无引用」，会漏掉这一批声明式键，
    界面上直接显示原始 key（例：头像选择器的 19 个图标标签）。
    """
    repo = Path(__file__).resolve().parents[3]
    _assert_no_missing(_missing_for(repo, _KEY_LITERAL), "labelKey 等声明式引用")
