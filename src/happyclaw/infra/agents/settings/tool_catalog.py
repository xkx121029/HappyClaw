"""Built-in agent tool catalog for tool-settings UI and disable policy."""

from __future__ import annotations

from collections.abc import Mapping
from dataclasses import dataclass
from typing import Any

# Tools that must remain available; ignored if present in ``tools_disabled``.
CRITICAL_TOOLS: frozenset[str] = frozenset(
    {
        "ls",
        "read_file",
        "glob",
        "grep",
        "write_todos",
        "task",
    }
)

# Conditionally loaded tools — marked ``available=false`` when gated off.
_WEB_SEARCH_TOOLS: frozenset[str] = frozenset(
    {
        "tavily_search",
        "brave_search",
        "deepseek_search",
        "google_search",
        "kimi_search",
        "yuanbao_search",
        "searchfree_search",
        "happysearch_search",
    }
)
_MEDIA_TOOLS: frozenset[str] = frozenset({"generate_image", "generate_video"})
_MEMORY_TOOLS: frozenset[str] = frozenset({"memory_search", "memory_get", "memory_save"})
# 设备链路（HappyClaw ↔ 手机 App）：未配对时不可用；离线时也会从模型工具列表剔除。
_DEVICE_LINK_TOOLS: frozenset[str] = frozenset(
    {
        "phone_screenshot",
        "phone_ui_tree",
        "phone_list_apps",
        "phone_tap",
        "phone_swipe",
        "phone_type_text",
    }
)


# 本机 adb 通道：主机没有 adb 可执行文件时不可用。
_ADB_TOOLS: frozenset[str] = frozenset(
    {
        "adb_devices",
        "adb_shell",
        "adb_install",
        "adb_uninstall",
        "adb_screenshot",
        "adb_tap",
        "adb_swipe",
        "adb_input_text",
        "adb_keyevent",
    }
)


@dataclass(frozen=True)
class BuiltinToolEntry:
    name: str
    category: str


# Runtime tool names exposed in the tool-settings dialog (MCP excluded).
BUILTIN_TOOL_CATALOG: tuple[BuiltinToolEntry, ...] = (
    # filesystem / orchestration (critical ones still listed, disableable=false)
    BuiltinToolEntry("ls", "filesystem"),
    BuiltinToolEntry("read_file", "filesystem"),
    BuiltinToolEntry("write_file", "filesystem"),
    BuiltinToolEntry("edit_file", "filesystem"),
    BuiltinToolEntry("glob", "filesystem"),
    BuiltinToolEntry("grep", "filesystem"),
    BuiltinToolEntry("execute", "filesystem"),
    BuiltinToolEntry("write_todos", "orchestration"),
    BuiltinToolEntry("task", "orchestration"),
    # harness builtins
    BuiltinToolEntry("current_time", "misc"),
    BuiltinToolEntry("web_fetch", "web"),
    BuiltinToolEntry("browser_use", "web"),
    BuiltinToolEntry("desktop_screenshot", "web"),
    BuiltinToolEntry("send_file_to_user", "misc"),
    BuiltinToolEntry("read_env_file", "misc"),
    BuiltinToolEntry("write_env_file", "misc"),
    BuiltinToolEntry("ask_user_question", "interaction"),
    BuiltinToolEntry("tavily_search", "web"),
    BuiltinToolEntry("brave_search", "web"),
    BuiltinToolEntry("deepseek_search", "web"),
    BuiltinToolEntry("google_search", "web"),
    BuiltinToolEntry("kimi_search", "web"),
    BuiltinToolEntry("yuanbao_search", "web"),
    BuiltinToolEntry("searchfree_search", "web"),
    BuiltinToolEntry("happysearch_search", "web"),
    BuiltinToolEntry("generate_image", "media"),
    BuiltinToolEntry("generate_video", "media"),
    BuiltinToolEntry("memory_search", "memory"),
    BuiltinToolEntry("memory_get", "memory"),
    BuiltinToolEntry("memory_save", "memory"),
    BuiltinToolEntry("acp_runner", "misc"),
    # HappyClaw host tools
    BuiltinToolEntry("cronjob_list", "cron"),
    BuiltinToolEntry("cronjob_get", "cron"),
    BuiltinToolEntry("cronjob_create", "cron"),
    BuiltinToolEntry("cronjob_update", "cron"),
    BuiltinToolEntry("cronjob_delete", "cron"),
    BuiltinToolEntry("cronjob_run_now", "cron"),
    BuiltinToolEntry("search_knowledge", "knowledge"),
    BuiltinToolEntry("phone_screenshot", "mobile"),
    BuiltinToolEntry("phone_ui_tree", "mobile"),
    BuiltinToolEntry("phone_list_apps", "mobile"),
    BuiltinToolEntry("phone_tap", "mobile"),
    BuiltinToolEntry("phone_swipe", "mobile"),
    BuiltinToolEntry("phone_type_text", "mobile"),
    BuiltinToolEntry("adb_devices", "mobile"),
    BuiltinToolEntry("adb_shell", "mobile"),
    BuiltinToolEntry("adb_install", "mobile"),
    BuiltinToolEntry("adb_uninstall", "mobile"),
    BuiltinToolEntry("adb_screenshot", "mobile"),
    BuiltinToolEntry("adb_tap", "mobile"),
    BuiltinToolEntry("adb_swipe", "mobile"),
    BuiltinToolEntry("adb_input_text", "mobile"),
    BuiltinToolEntry("adb_keyevent", "mobile"),
    BuiltinToolEntry("agent_list", "teams"),
    BuiltinToolEntry("ask_agent", "teams"),
)


def normalize_tools_disabled(raw: object) -> list[str]:
    """Normalize a config value to a sorted denylist, dropping critical tools."""
    if not isinstance(raw, list):
        return []
    names = {str(x).strip() for x in raw if str(x).strip()}
    return sorted(names - CRITICAL_TOOLS)


def tools_disabled_set(cfg: Mapping[str, Any]) -> set[str]:
    """Return disabled built-in tool names from agent config (critical stripped)."""
    return set(normalize_tools_disabled(cfg.get("tools_disabled")))


def plugin_tool_explicitly_disabled(
    cfg: Mapping[str, Any],
    *,
    plugin_id: str,
    tool_name: str,
) -> bool:
    """True when agent config opts out of a plugin tool with ``enabled: false``."""
    raw_plugins = cfg.get("plugins")
    if not isinstance(raw_plugins, dict):
        return False
    plugin_entry = raw_plugins.get(plugin_id)
    if not isinstance(plugin_entry, dict):
        return False
    tools_map = plugin_entry.get("tools")
    if not isinstance(tools_map, dict):
        return False
    tool_cfg = tools_map.get(tool_name)
    if not isinstance(tool_cfg, dict) or "enabled" not in tool_cfg:
        return False
    return not bool(tool_cfg.get("enabled"))


def agent_plugin_enabled(cfg: Mapping[str, Any], plugin_id: str) -> bool:
    """Whether a plugin is enabled for this agent (missing switch defaults on)."""
    raw_plugins = cfg.get("plugins")
    if not isinstance(raw_plugins, dict):
        return True
    plugin_entry = raw_plugins.get(plugin_id)
    if not isinstance(plugin_entry, dict) or "enabled" not in plugin_entry:
        return True
    return bool(plugin_entry.get("enabled"))


def plugin_tools_disabled_names(
    cfg: Mapping[str, Any],
    *,
    registered_tools: list[tuple[str, str]],
    global_plugins: Mapping[str, bool] | None = None,
) -> set[str]:
    """Plugin tool names that should be hidden from the model."""
    global_plugins = global_plugins or {}
    out: set[str] = set()
    for plugin_id, tool_name in registered_tools:
        if global_plugins.get(plugin_id) is False:
            continue
        if not agent_plugin_enabled(cfg, plugin_id) or plugin_tool_explicitly_disabled(
            cfg,
            plugin_id=plugin_id,
            tool_name=tool_name,
        ):
            out.add(tool_name)
    return out


def effective_tools_disabled(
    cfg: Mapping[str, Any],
    *,
    registered_plugin_tools: list[tuple[str, str]] | None = None,
    global_plugins: Mapping[str, bool] | None = None,
) -> set[str]:
    """Builtin denylist plus explicitly disabled plugin tool names."""
    disabled = tools_disabled_set(cfg)
    if registered_plugin_tools:
        disabled |= plugin_tools_disabled_names(
            cfg,
            registered_tools=registered_plugin_tools,
            global_plugins=global_plugins,
        )
    return disabled - CRITICAL_TOOLS


def builtin_tool_available(
    name: str,
    *,
    agent_cfg: Mapping[str, Any],
    device_link_enabled: bool = False,
    adb_enabled: bool = True,
    search_source: str | None = None,
) -> bool:
    """Whether a catalog builtin is expected to be mounted for this agent."""
    if name in _DEVICE_LINK_TOOLS:
        return device_link_enabled
    if name in _ADB_TOOLS:
        return adb_enabled
    if name in _MEMORY_TOOLS:
        mem = agent_cfg.get("memory")
        if isinstance(mem, dict) and isinstance(mem.get("memory_enabled"), bool):
            return bool(mem["memory_enabled"])
        return True
    if name in _MEDIA_TOOLS:
        media = agent_cfg.get("media_generation")
        if media is False:
            return False
        return not (isinstance(media, dict) and media.get("enabled") is False)
    if name == "happysearch_search":
        effective = search_source or "happysearch"
        return (
            effective in ("happysearch", "both") and agent_cfg.get("web_search_tools") is not False
        )
    if name == "searchfree_search":
        return (search_source or "happysearch") == "searchfree" and agent_cfg.get(
            "web_search_tools"
        ) is not False
    if name in _WEB_SEARCH_TOOLS:
        return agent_cfg.get("web_search_tools") is not False
    if name == "acp_runner":
        acp = agent_cfg.get("acp")
        if isinstance(acp, dict):
            return bool(acp.get("tool_enabled", False))
        return False
    return True


__all__ = [
    "BUILTIN_TOOL_CATALOG",
    "BuiltinToolEntry",
    "CRITICAL_TOOLS",
    "agent_plugin_enabled",
    "builtin_tool_available",
    "effective_tools_disabled",
    "normalize_tools_disabled",
    "plugin_tool_explicitly_disabled",
    "plugin_tools_disabled_names",
    "tools_disabled_set", "MANAGED_AGENT_TOOLS", "MANAGED_CRON_TOOLS", "MANAGED_FILE_TOOLS", "MANAGED_KNOWLEDGE_TOOLS", "MANAGED_MEMORY_TOOLS",
]

# Ported from HappyClaw v1.0.3
# HappyClaw tools a managed expert can actually turn on. The runner keeps its own
# file, shell, and web tools; these are the loopback tools HappyClaw attaches.
MANAGED_FILE_TOOLS: tuple[str, ...] = ("send_file_to_user",)

MANAGED_MEMORY_TOOLS: tuple[str, ...] = ("memory_search", "memory_get", "memory_save")

MANAGED_CRON_TOOLS: tuple[str, ...] = (
    "cronjob_list",
    "cronjob_get",
    "cronjob_create",
    "cronjob_update",
    "cronjob_delete",
    "cronjob_run_now",
)

MANAGED_KNOWLEDGE_TOOLS: tuple[str, ...] = ("search_knowledge",)

MANAGED_AGENT_TOOLS: tuple[str, ...] = ("agent_list", "ask_agent")
