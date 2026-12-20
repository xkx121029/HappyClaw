"""zh/en locale files must stay in lockstep.

单人化清理同时在 ``zh.json``/``en.json`` 里删词条；只改一边、或删出空字符串时界面
会出现原始 key 或空白文案。这里守住三条契约：键集合一致、无空值、无只在一侧存在的
命名空间。
"""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

_LOCALES = ("zh", "en")


def _repo_root() -> Path:
    return Path(__file__).resolve().parents[3]


def _load(locale: str) -> dict[str, Any]:
    path = _repo_root() / "dashboard" / "src" / "locales" / f"{locale}.json"
    return json.loads(path.read_text(encoding="utf-8"))


def _leaves(obj: Any, prefix: str = "") -> dict[str, Any]:
    out: dict[str, Any] = {}
    if isinstance(obj, dict):
        for name, value in obj.items():
            path = f"{prefix}.{name}" if prefix else str(name)
            if isinstance(value, dict):
                out |= _leaves(value, path)
            else:
                out[path] = value
    return out


def test_locale_key_sets_match() -> None:
    zh = _leaves(_load("zh"))
    en = _leaves(_load("en"))
    missing_in_en = sorted(set(zh) - set(en))
    missing_in_zh = sorted(set(en) - set(zh))
    assert not missing_in_en, f"en.json 缺少这些键（zh 有）：{missing_in_en}"
    assert not missing_in_zh, f"zh.json 缺少这些键（en 有）：{missing_in_zh}"


def test_locale_values_are_not_blank() -> None:
    blanks: list[str] = []
    for locale in _LOCALES:
        for key, value in _leaves(_load(locale)).items():
            if not isinstance(value, str) or not value.strip():
                blanks.append(f"{locale}:{key}")
    assert not blanks, f"以下词条为空或非字符串：{sorted(blanks)}"


def test_locale_top_level_namespaces_match() -> None:
    zh_ns = sorted(_load("zh"))
    en_ns = sorted(_load("en"))
    assert zh_ns == en_ns, f"顶层命名空间不一致：zh-only={set(zh_ns) - set(en_ns)}, en-only={set(en_ns) - set(zh_ns)}"
