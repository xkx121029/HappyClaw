"""单人化文案守卫：面向用户的内置文案不得再指向「管理员」。

单人本地工具没有管理员角色，这类措辞会让用户去找一个并不存在的操作人。
守卫覆盖后端与仪表盘的全部内置文案（含 IM / 记忆维护等非 errors 命名空间）。
"""

from __future__ import annotations

import json
from collections.abc import Iterator
from pathlib import Path
from typing import Any

import pytest

_REPO = Path(__file__).resolve().parents[3]

_BANNED_PHRASES = (
    "联系管理员",
    "contact an administrator",
    "ask an administrator",
)

_BUNDLES = {
    "backend-zh": _REPO / "src/happyclaw/i18n/zh.json",
    "backend-en": _REPO / "src/happyclaw/i18n/en.json",
    "dashboard-zh": _REPO / "dashboard/src/locales/zh.json",
    "dashboard-en": _REPO / "dashboard/src/locales/en.json",
}


def _string_leaves(node: Any, prefix: str = "") -> Iterator[tuple[str, str]]:
    if isinstance(node, dict):
        for key, value in node.items():
            yield from _string_leaves(value, f"{prefix}.{key}" if prefix else str(key))
    elif isinstance(node, list):
        for index, value in enumerate(node):
            yield from _string_leaves(value, f"{prefix}[{index}]")
    elif isinstance(node, str):
        yield prefix, node


@pytest.mark.parametrize("bundle", sorted(_BUNDLES))
def test_user_facing_copy_has_no_admin_referral(bundle: str) -> None:
    data = json.loads(_BUNDLES[bundle].read_text(encoding="utf-8"))
    banned = tuple(phrase.lower() for phrase in _BANNED_PHRASES)
    offenders = [
        f"{key}: {text}"
        for key, text in _string_leaves(data)
        if any(phrase in text.lower() for phrase in banned)
    ]
    assert offenders == []
