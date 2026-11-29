from __future__ import annotations

import re
from typing import Any

DEFAULT_PROJECT_KEY = "default"
DEFAULT_SESSION_LIMIT = 20
MAX_SESSION_LIMIT = 100
_BUSY_STATES = frozenset({"running", "working"})

BAO_PREFS_KEY = "bao"
DEFAULT_BAO_NAME = "宝"
DEFAULT_BAO_SHAPE = "pebble"
DEFAULT_BAO_COLOR = "black"
BAO_NAME_MAX = 24
BAO_LOOK_MAX = 32
_BAO_LOOK_RE = re.compile(r"^[a-z][a-z0-9-]{0,31}$")
_BAO_HEX_RE = re.compile(r"^#[0-9a-fA-F]{6}$")
_UNSET: Any = object()
CHAT_HISTORY_LIMIT = 30
CHAT_CONTEXT_MESSAGES = 12

_WAIT_MARKERS = ("再等", "等等", "等一下", "先等", "稍等")
_OVERVIEW_MARKERS = ("有哪些项目", "有什么项目", "项目有哪些", "看看项目", "有哪些工作区")
_STATUS_MARKERS = (
    "怎么样了",
    "怎么样",
    "进度",
    "完成了吗",
    "完成没",
    "好了吗",
    "做到哪",
    "状态",
)
_ALSO_MARKERS = ("把那个也", "也一起", "一起做", "顺便把", "那个也")
_RETRY_MARKERS = ("再试一次", "重试", "继续那个")
_CANCEL_MARKERS = ("算了", "不用了", "取消")
_TARGET_PREFIXES = ("派给", "交给")

_REPLY_TEXT = {
    "wait": "好，我继续盯着。完成、卡住或需要你决定时我再叫你。",
    "cancel": "好，这条我不再跟了。",
    "no_task": "我这边还没有可以接着做的任务，先告诉我要做什么。",
    "clarify": "要把这件事派给哪个项目或专家？",
    "busy": "那个会话还在回复中，等这一回合结束我再派。",
    "dispatch": "已经派给 {agent}，我盯着进度，有结果或卡住会告诉你。",
    "team_member": "「{agent}」是团队「{team}」的成员，不能直接派活；请派给这个团队，或该项目里的会话。",
    "overview": "现在有 {count} 个项目，共 {agents} 位专家。{names}",
    "status_empty": "目前还没有派出去的任务。",
    "status": "最近的任务：{summary}",
}
