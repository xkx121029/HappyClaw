"""zh/en 同键插值占位符必须一致。

同一文案键两语言的 ``{placeholder}`` 集合不一致时，``t(key, {...})`` 在另一语言下
要么把 ``{name}`` 原样渲染进界面，要么参数被静默丢弃。单人化清理大批量增删词条时
最容易引入这类漂移，这里当场标红。``{{...}}``（转义花括号）与 ICU ``{count, number}``
格式串不参与扫描。
"""

from __future__ import annotations

import json
import re
from pathlib import Path
from typing import Any

_PLACEHOLDER = re.compile(r"(?<!\{)\{([A-Za-z0-9_]+)\}(?!\})")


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


def test_locale_placeholder_sets_match() -> None:
    zh = _leaves(_load("zh"))
    en = _leaves(_load("en"))
    drifted: list[str] = []
    for key in sorted(set(zh) | set(en)):
        zh_values = str(zh.get(key, ""))
        en_values = str(en.get(key, ""))
        zh_ph = sorted(set(_PLACEHOLDER.findall(zh_values)))
        en_ph = sorted(set(_PLACEHOLDER.findall(en_values)))
        if zh_ph != en_ph:
            drifted.append(f"{key}: zh={zh_ph} en={en_ph}")
    assert not drifted, "以下键的 zh/en 占位符集合不一致（插值会跑偏）：\n" + "\n".join(
        f"- {item}" for item in drifted
    )
