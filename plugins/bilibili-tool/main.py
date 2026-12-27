"""B站工具箱 —— Rust `bili` CLI 的薄适配层。

所有网络、签名、解析与上传逻辑都在 ``rust/`` 编译出的 ``bin/bili`` 中完成；
本文件只负责：定位二进制、拼装 argv、把 JSON 结果原样交给 Agent / 插件页面。

输出约定：每个工具返回**一个 JSON 字符串**（CLI 的原样 stdout），页面端
``ui/dist/index.js`` 会解析它；失败时抛出带可读原因的异常。
"""

from __future__ import annotations

import asyncio
import json
import os
import shutil
import subprocess
import threading
import time
from pathlib import Path

from happyclaw_harness.plugins import PluginContext

_PLUGIN_DIR = Path(__file__).resolve().parent
_DEFAULT_TIMEOUT = 120
_UPLOAD_TIMEOUT = 580
_STEP_TIMEOUT = 240


def _data_dir() -> Path:
    """Mirror the Rust CLI's data directory resolution."""
    custom = os.environ.get("HAPPYCLAW_BILI_DATA_DIR", "").strip()
    if custom:
        return Path(custom)
    home = os.environ.get("HAPPYCLAW_HOME", "").strip()
    if home:
        return Path(home) / "plugin-data" / "bilibili-tool"
    try:
        from happyclaw.infra.utils.paths import PathLayout

        return PathLayout.from_env().root / "plugin-data" / "bilibili-tool"
    except Exception:
        pass
    base = os.environ.get("USERPROFILE") or os.environ.get("HOME") or "."
    return Path(base) / ".happyclaw" / "plugin-data" / "bilibili-tool"


def _binary() -> str:
    """Resolve the Rust CLI: env override → bundled bin/ → PATH."""
    override = os.environ.get("HAPPYCLAW_BILI_BIN")
    if override and Path(override).is_file():
        return override
    names = ("bili.exe", "bili") if os.name == "nt" else ("bili", "bili.exe")
    for name in names:
        candidate = _PLUGIN_DIR / "bin" / name
        if candidate.is_file():
            return str(candidate)
    found = shutil.which("bili")
    if found:
        return found
    raise RuntimeError(
        "BILI_NOT_FOUND: 找不到 bili 可执行文件。"
        "请用 scripts/packaging/build_bilibili_plugin.py 重新打包，"
        "或设置环境变量 HAPPYCLAW_BILI_BIN 指向已编译的 bili。"
    )


def _run(args: list[str], timeout: int = _DEFAULT_TIMEOUT) -> dict:
    """Run the CLI and return its JSON document; raise on non-zero exit."""
    env = os.environ.copy()
    env["HAPPYCLAW_BILI_DATA_DIR"] = str(_data_dir())
    try:
        proc = subprocess.run(
            [_binary(), *args],
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=timeout,
            env=env,
            check=False,
        )
    except subprocess.TimeoutExpired as exc:
        raise RuntimeError(f"B站命令超时（{timeout}s）: {' '.join(args[:2])}") from exc
    raw = (proc.stdout or "").strip()
    payload = None
    if raw:
        try:
            payload = json.loads(raw)
        except json.JSONDecodeError:
            payload = None
    if proc.returncode != 0:
        message = ""
        if isinstance(payload, dict) and isinstance(payload.get("error"), dict):
            error = payload["error"]
            message = str(error.get("message") or error.get("code") or "")
        detail = message or (proc.stderr or "").strip() or raw
        raise RuntimeError(detail or f"bili 退出码 {proc.returncode}")
    if payload is None:
        payload = {"text": raw}
    return payload


def _json(payload: dict) -> str:
    return json.dumps(payload, ensure_ascii=False)


# ---------------------------------------------------------------------------
# 账号
# ---------------------------------------------------------------------------


async def bili_auth_status() -> str:
    """查看 B 站登录状态（昵称、UID、等级、Cookie 是否已保存）。"""
    return _json(await asyncio.to_thread(_run, ["auth", "status"]))


async def bili_auth_qr() -> str:
    """生成扫码登录二维码（返回 SVG 与 qrcode_key，约 3 分钟有效）。"""
    return _json(await asyncio.to_thread(_run, ["auth", "qr"]))


async def bili_auth_poll(qrcode_key: str) -> str:
    """轮询扫码结果；status=confirmed 时会自动保存 Cookie。"""
    return _json(await asyncio.to_thread(_run, ["auth", "poll", "--qrcode-key", qrcode_key]))


async def bili_auth_logout() -> str:
    """退出登录并删除本地保存的 Cookie。"""
    return _json(await asyncio.to_thread(_run, ["auth", "logout"]))


# ---------------------------------------------------------------------------
# 只读内容
# ---------------------------------------------------------------------------


async def bili_search(
    keyword: str,
    page: int = 1,
    page_size: int = 20,
    order: str = "totalrank",
) -> str:
    """按关键词搜索视频；order 支持 totalrank/click/pubdate/dm/stow。"""
    return _json(
        await asyncio.to_thread(
            _run,
            [
                "search",
                keyword,
                "--page",
                str(max(1, int(page))),
                "--page-size",
                str(max(1, min(50, int(page_size)))),
                "--order",
                order or "totalrank",
            ],
        )
    )


async def bili_video(bvid: str) -> str:
    """获取视频元数据（标题、UP 主、分P、cid、统计），支持 BV/av/链接。"""
    return _json(await asyncio.to_thread(_run, ["video", bvid]))


async def bili_subtitle(bvid: str, cid: int | None = None, lang: str = "zh") -> str:
    """读取字幕轨与逐句时间轴；没有字幕时返回空轨。"""
    args = ["subtitle", bvid, "--lang", lang or "zh"]
    if cid:
        args += ["--cid", str(int(cid))]
    return _json(await asyncio.to_thread(_run, args))


async def bili_playurl(bvid: str, cid: int | None = None, qn: int = 80) -> str:
    """获取 DASH 视频/音频直链（只读，不下载文件）。"""
    args = ["playurl", bvid, "--qn", str(int(qn))]
    if cid:
        args += ["--cid", str(int(cid))]
    return _json(await asyncio.to_thread(_run, args))


async def bili_danmaku(bvid: str, cid: int | None = None, limit: int = 200) -> str:
    """读取弹幕（按时间前 N 条），返回时间、颜色与文本。"""
    args = ["danmaku", bvid, "--limit", str(max(1, int(limit)))]
    if cid:
        args += ["--cid", str(int(cid))]
    return _json(await asyncio.to_thread(_run, args))


async def bili_comments(bvid: str, page: int = 1, size: int = 20) -> str:
    """读取视频一级评论（按热度/时间由 B 站返回顺序决定）。"""
    return _json(
        await asyncio.to_thread(
            _run,
            ["comments", bvid, "--page", str(max(1, int(page))), "--size", str(max(1, int(size)))],
        )
    )


# ---------------------------------------------------------------------------
# 写操作（必须 confirm=true）
# ---------------------------------------------------------------------------


async def bili_interact(
    action: str,
    bvid: str,
    value: str = "",
    uid: int | None = None,
    folder_id: int | None = None,
    root: int | None = None,
    parent: int | None = None,
    confirm: bool = False,
) -> str:
    """点赞/投币/收藏/关注/取关/分享/评论/回复评论；写操作必须显式 confirm=true。"""
    if not confirm:
        raise RuntimeError("写操作需要 confirm=true（请先在页面上确认）")
    args = ["interact", action, bvid, "--confirm"]
    if value:
        args += ["--value", value]
    if uid:
        args += ["--uid", str(int(uid))]
    if folder_id:
        args += ["--folder-id", str(int(folder_id))]
    if root:
        args += ["--root", str(int(root))]
    if parent:
        args += ["--parent", str(int(parent))]
    return _json(await asyncio.to_thread(_run, args))


async def bili_upload_stage(
    file_path: str,
    title: str,
    cover_path: str = "",
    desc: str = "",
    tid: int = 21,
    tags: str = "",
    dtime: int = 0,
    copyright: int = 1,
) -> str:
    """投稿第一步：校验文件与稿件元数据，落 staging 草稿（24 小时有效）。"""
    args = [
        "upload",
        "stage",
        "--file",
        file_path,
        "--title",
        title,
        "--desc",
        desc or "",
        "--tid",
        str(int(tid)),
        "--tags",
        tags or "",
        "--dtime",
        str(int(dtime)),
        "--copyright",
        str(int(copyright)),
    ]
    if cover_path:
        args += ["--cover", cover_path]
    return _json(await asyncio.to_thread(_run, args, _UPLOAD_TIMEOUT))


async def bili_upload_commit(
    stage_id: str,
    confirm: bool = False,
    idempotency_key: str = "",
) -> str:
    """投稿第二步：确认后上传并发布 staging 草稿；同一 stage_id 幂等。"""
    args = ["upload", "commit", "--stage-id", stage_id]
    if confirm:
        args.append("--confirm")
    if idempotency_key:
        args += ["--idempotency-key", idempotency_key]
    return _json(await asyncio.to_thread(_run, args, _UPLOAD_TIMEOUT))


# ---------------------------------------------------------------------------
# 抽帧 / 日报 / 诊断
# ---------------------------------------------------------------------------


async def bili_frames(
    bvid: str,
    cid: int | None = None,
    count: int = 6,
    out_dir: str = "",
) -> str:
    """用 ffmpeg 抽取 N 张关键帧；返回保存路径（需要本机安装 ffmpeg）。"""
    args = ["frames", bvid, "--count", str(max(1, min(24, int(count))))]
    if cid:
        args += ["--cid", str(int(cid))]
    if out_dir:
        args += ["--out-dir", out_dir]
    return _json(await asyncio.to_thread(_run, args))


async def bili_daily_digest(keyword: str = "AI Agent", days: int = 1, limit: int = 20) -> str:
    """抓取关键词下的热门视频并生成 Markdown 日报（同日同关键词覆盖）。"""
    return _json(
        await asyncio.to_thread(
            _run,
            [
                "report",
                "daily",
                "--keyword",
                keyword or "AI Agent",
                "--days",
                str(max(1, int(days))),
                "--limit",
                str(max(1, min(50, int(limit)))),
            ],
        )
    )


async def bili_reports_list() -> str:
    """列出已生成的日报文件。"""
    return _json(await asyncio.to_thread(_run, ["report", "list"]))


async def bili_doctor() -> str:
    """检查数据目录、Cookie、ffmpeg 与 dry-run 状态。"""
    return _json(await asyncio.to_thread(_run, ["doctor"]))


# ---------------------------------------------------------------------------
# 社区：推荐流、观看、动态、私信
# ---------------------------------------------------------------------------


async def bili_feed(source: str = "rcmd", limit: int = 12) -> str:
    """获取推荐视频流（rcmd 首页推荐 / popular 热门）。"""
    return _json(
        await asyncio.to_thread(
            _run,
            ["feed", "--source", source or "rcmd", "--limit", str(max(1, min(30, int(limit))))],
        )
    )


async def bili_watch(
    bvid: str,
    cid: int | None = None,
    seconds: int = 30,
    confirm: bool = False,
) -> str:
    """上报观看心跳（写入观看历史）；写操作必须 confirm=true。"""
    if not confirm:
        raise RuntimeError("写操作需要 confirm=true（请先在页面上确认）")
    args = ["watch", bvid, "--seconds", str(max(1, int(seconds))), "--confirm"]
    if cid:
        args += ["--cid", str(int(cid))]
    return _json(await asyncio.to_thread(_run, args))


async def bili_dynamic_post(
    content: str,
    images: str = "",
    confirm: bool = False,
) -> str:
    """发布动态（纯文本，或最多 9 张图片的 URL/本机路径）；必须 confirm=true。"""
    if not confirm:
        raise RuntimeError("写操作需要 confirm=true（请先在页面上确认）")
    args = ["dynamic", "post", "--content", content, "--confirm"]
    if images:
        args += ["--images", images]
    return _json(await asyncio.to_thread(_run, args))


async def bili_dynamic_list(uid: int | None = None, limit: int = 20) -> str:
    """列出自己（或指定 UID）最近的动态。"""
    args = ["dynamic", "list", "--limit", str(max(1, min(50, int(limit))))]
    if uid:
        args += ["--uid", str(int(uid))]
    return _json(await asyncio.to_thread(_run, args))


async def bili_dm_sessions() -> str:
    """列出私信会话（含未读数与最后一条消息）。"""
    return _json(await asyncio.to_thread(_run, ["dm", "sessions"]))


async def bili_dm_messages(talker_id: int, size: int = 20) -> str:
    """读取与某个 UID 的私信消息（按时间升序）。"""
    return _json(
        await asyncio.to_thread(
            _run,
            ["dm", "messages", str(int(talker_id)), "--size", str(max(1, min(100, int(size))))],
        )
    )


async def bili_dm_send(to_uid: int, content: str, confirm: bool = False) -> str:
    """发送私信给指定 UID；必须 confirm=true。"""
    if not confirm:
        raise RuntimeError("写操作需要 confirm=true（请先在页面上确认）")
    return _json(
        await asyncio.to_thread(
            _run,
            ["dm", "send", "--to", str(int(to_uid)), "--content", content, "--confirm"],
        )
    )


async def bili_dm_reply(talker_id: int, content: str, confirm: bool = False) -> str:
    """回复某个会话（talker_id）的私信；必须 confirm=true。"""
    if not confirm:
        raise RuntimeError("写操作需要 confirm=true（请先在页面上确认）")
    return _json(
        await asyncio.to_thread(
            _run,
            [
                "dm",
                "reply",
                "--talker-id",
                str(int(talker_id)),
                "--content",
                content,
                "--confirm",
            ],
        )
    )


# ---------------------------------------------------------------------------
# 自循环
# ---------------------------------------------------------------------------

_KIND_TO_PROTOCOL = {
    "openai": "openai",
    "anthropic": "anthropic",
    "ollama": "openai",
    "azure": "openai",
    "gemini": "openai",
}

_RUNNER_LOCK = threading.Lock()
_RUNNER_THREAD: threading.Thread | None = None
_RUNNER_STOP = threading.Event()
_RUNNER_STATE: dict = {
    "started_at": 0,
    "last_tick": 0,
    "last_result": None,
    "last_error": "",
}


def _read_loop_config() -> dict:
    path = _data_dir() / "loop" / "config.json"
    try:
        data = json.loads(path.read_text(encoding="utf-8-sig"))
    except (OSError, ValueError):
        return {}
    return data if isinstance(data, dict) else {}


def _has_cookie() -> bool:
    raw = os.environ.get("BILI_COOKIE", "").strip()
    if raw:
        return "SESSDATA=" in raw
    path = _data_dir() / "credentials.json"
    try:
        data = json.loads(path.read_text(encoding="utf-8-sig"))
    except (OSError, ValueError):
        return False
    return bool(isinstance(data, dict) and str(data.get("sessdata") or "").strip())


def _runner_snapshot() -> dict:
    thread = _RUNNER_THREAD
    alive = bool(thread is not None and thread.is_alive())
    last_tick = int(_RUNNER_STATE.get("last_tick") or 0)
    return {
        "running": alive,
        "started_at": int(_RUNNER_STATE.get("started_at") or 0),
        "last_tick": last_tick,
        "last_tick_text": (
            time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(last_tick)) if last_tick else ""
        ),
        "last_result": _RUNNER_STATE.get("last_result"),
        "last_error": str(_RUNNER_STATE.get("last_error") or ""),
    }


def _with_runner(status: dict) -> dict:
    if isinstance(status, dict):
        merged = dict(status)
        merged["runner"] = _runner_snapshot()
        return merged
    return {"runner": _runner_snapshot()}


def _runner_loop(stop: threading.Event) -> None:
    """Daemon loop: one `loop step` per tick, sleeping according to the outcome."""
    while not stop.is_set():
        if not _read_loop_config().get("enabled"):
            break
        try:
            outcome = _run(["loop", "step", "--confirm"], timeout=_STEP_TIMEOUT)
        except Exception as exc:  # noqa: BLE001 - keep the daemon alive on transient errors
            _RUNNER_STATE["last_tick"] = int(time.time())
            _RUNNER_STATE["last_error"] = str(exc)
            stop.wait(15)
            continue
        _RUNNER_STATE["last_tick"] = int(time.time())
        _RUNNER_STATE["last_result"] = outcome
        _RUNNER_STATE["last_error"] = ""
        if outcome.get("stopped"):
            # Risk control / login expired: stop and persist enabled=false so a
            # host restart does not resume a blocked account.
            _RUNNER_STATE["last_error"] = str(outcome.get("stopped_reason") or "stopped")
            try:
                _run(["loop", "config", "--payload", json.dumps({"enabled": False})])
            except Exception:  # noqa: BLE001
                pass
            break
        reason = str(outcome.get("reason") or "")
        if reason == "off_hours":
            wait = 30
        elif reason == "cooldown":
            wait = max(1, int(outcome.get("retry_after") or 5))
        elif outcome.get("executed"):
            base = int(_read_loop_config().get("min_interval_seconds") or 0)
            wait = max(2, base) + int(time.time()) % 3
        else:
            wait = 60
        stop.wait(wait)


def _runner_start() -> bool:
    global _RUNNER_THREAD, _RUNNER_STOP
    with _RUNNER_LOCK:
        if _RUNNER_THREAD is not None and _RUNNER_THREAD.is_alive():
            return False
        stop = threading.Event()
        _RUNNER_STOP = stop
        _RUNNER_STATE.update(
            {
                "started_at": int(time.time()),
                "last_tick": 0,
                "last_result": None,
                "last_error": "",
            }
        )
        thread = threading.Thread(
            target=_runner_loop,
            args=(stop,),
            name="bili-autoloop",
            daemon=True,
        )
        _RUNNER_THREAD = thread
        thread.start()
        return True


def _runner_stop(timeout: float = 8.0) -> bool:
    with _RUNNER_LOCK:
        stop = _RUNNER_STOP
        thread = _RUNNER_THREAD
    stop.set()
    if thread is not None and thread.is_alive():
        thread.join(timeout=timeout)
        return not thread.is_alive()
    return True


def _protocol_for(kind: str) -> str:
    mapping = _KIND_TO_PROTOCOL
    try:
        from happyclaw.infra.agents.providers.store import KIND_TO_PROTOCOL

        mapping = KIND_TO_PROTOCOL
    except Exception:  # noqa: BLE001 - standalone usage outside the host
        pass
    return mapping.get(str(kind or "").strip().lower(), "openai")


def _hca_provider_rows() -> list:
    """Read provider rows from the HappyClaw (HCA) host database."""
    from happyclaw.config import load_config
    from happyclaw.infra.db.factory import open_database
    from happyclaw.infra.db.repos.providers import ProviderRepo
    from happyclaw.infra.utils.paths import PathLayout

    paths = PathLayout.from_env()
    config = load_config(paths.root / "config.json")
    db = open_database(config, paths)
    try:
        return list(ProviderRepo(db).list_all())
    finally:
        db.close()


def _hca_models_sync() -> list[dict]:
    from happyclaw.infra.agents.providers.model_flags import is_chat_eligible_model

    items: list[dict] = []
    for row in _hca_provider_rows():
        if not int(getattr(row, "enabled", 0) or 0):
            continue
        base_url = str(getattr(row, "base_url", "") or "").strip()
        api_key = str(getattr(row, "api_key", "") or "").strip()
        if not base_url or not api_key:
            continue
        protocol = _protocol_for(row.kind)
        supported = protocol == "openai"
        for model in row.get_models():
            if not is_chat_eligible_model(
                model, provider_name=row.name, provider_api_key=row.api_key
            ):
                continue
            model_id = str(model.get("id") or "").strip()
            if not model_id:
                continue
            items.append(
                {
                    "provider_name": row.name,
                    "provider_kind": row.kind,
                    "protocol": protocol,
                    "supported": supported,
                    "base_url": base_url,
                    "model": model_id,
                    "name": str(model.get("name") or model_id),
                    "label": f"{row.name} / {model_id}",
                }
            )
    return items


async def bili_loop_status() -> str:
    """读取自循环配置、今日计数、剩余额度、当前视频与最近动作（含常驻线程状态）。"""
    data = await asyncio.to_thread(_run, ["loop", "status"])
    return _json(_with_runner(data))


async def bili_loop_start() -> str:
    """一键启动自循环：校验登录、写入 enabled=true 并启动插件内常驻后台线程。"""
    status = await asyncio.to_thread(_run, ["loop", "status"])
    if not status.get("cookie_present"):
        raise RuntimeError("请先在「账号」页扫码登录 B 站后再启动自循环")
    if status.get("stopped_reason"):
        await asyncio.to_thread(_run, ["loop", "reset", "--what", "stop"])
    await asyncio.to_thread(
        _run, ["loop", "config", "--payload", json.dumps({"enabled": True})]
    )
    await asyncio.to_thread(_runner_start)
    fresh = await asyncio.to_thread(_run, ["loop", "status"])
    return _json(_with_runner(fresh))


async def bili_loop_stop() -> str:
    """停止自循环后台线程并写入 enabled=false。"""
    await asyncio.to_thread(_runner_stop)
    await asyncio.to_thread(
        _run, ["loop", "config", "--payload", json.dumps({"enabled": False})]
    )
    fresh = await asyncio.to_thread(_run, ["loop", "status"])
    return _json(_with_runner(fresh))


async def bili_loop_models() -> str:
    """从 HCA（HappyClaw 宿主）已配置的模型 provider 拉取可用模型列表。"""
    try:
        items = await asyncio.to_thread(_hca_models_sync)
    except Exception as exc:  # noqa: BLE001 - surface an actionable message
        raise RuntimeError(f"读取 HCA 模型列表失败: {exc}") from exc
    return _json({"items": items, "count": len(items)})


async def bili_loop_use_model(provider_name: str, model: str) -> str:
    """选用 HCA 模型：把 base_url / api_key / model 一键写入自循环工作模型配置。"""
    provider_name = (provider_name or "").strip()
    model = (model or "").strip()
    if not provider_name or not model:
        raise RuntimeError("请先选择要使用的 HCA 模型")

    def _resolve() -> tuple[str, str]:
        for row in _hca_provider_rows():
            if row.name != provider_name:
                continue
            if not int(getattr(row, "enabled", 0) or 0):
                raise RuntimeError(f"HCA provider {provider_name} 未启用")
            base_url = str(getattr(row, "base_url", "") or "").strip()
            api_key = str(getattr(row, "api_key", "") or "").strip()
            if not base_url or not api_key:
                raise RuntimeError(f"HCA provider {provider_name} 缺少 base_url 或 api_key")
            if _protocol_for(row.kind) != "openai":
                raise RuntimeError(
                    f"HCA provider {provider_name}（{row.kind}）不是 OpenAI 兼容协议，"
                    "当前工作模型只支持 /chat/completions 接口，请改选 OpenAI 兼容的 provider"
                )
            ids = {str(item.get("id") or "").strip() for item in row.get_models()}
            if model not in ids:
                raise RuntimeError(f"HCA provider {provider_name} 中不存在模型 {model}")
            return base_url, api_key
        raise RuntimeError(f"HCA 中未找到 provider：{provider_name}")

    base_url, api_key = await asyncio.to_thread(_resolve)
    payload = json.dumps(
        {
            "model": {
                "enabled": True,
                "base_url": base_url,
                "model": model,
                "api_key": api_key,
            }
        }
    )
    data = await asyncio.to_thread(_run, ["loop", "config", "--payload", payload])
    result = dict(data) if isinstance(data, dict) else {}
    result["used"] = {"provider_name": provider_name, "model": model, "base_url": base_url}
    return _json(result)


async def bili_loop_config(config_json: str = "") -> str:
    """查看自循环配置；传入 JSON 字符串（或配置文件路径）时合并保存。"""
    args = ["loop", "config"]
    if config_json:
        args += ["--payload", config_json]
    return _json(await asyncio.to_thread(_run, args))


async def bili_loop_step(confirm: bool = False, dry_run: bool = False) -> str:
    """按当前策略执行一步自循环动作；写操作必须 confirm=true。"""
    if not confirm and not dry_run:
        raise RuntimeError("写操作需要 confirm=true（请先在页面上确认）")
    args = ["loop", "step"]
    if confirm:
        args.append("--confirm")
    if dry_run:
        args.append("--dry-run")
    return _json(await asyncio.to_thread(_run, args))


async def bili_loop_run(
    cycles: int = 3,
    interval_seconds: int = 15,
    confirm: bool = False,
    dry_run: bool = False,
) -> str:
    """连续执行自循环（cycles=0 持续到超时或空闲）；写操作必须 confirm=true。"""
    if not confirm and not dry_run:
        raise RuntimeError("写操作需要 confirm=true（请先在页面上确认）")
    args = [
        "loop",
        "run",
        "--cycles",
        str(max(0, int(cycles))),
        "--interval-seconds",
        str(max(0, min(120, int(interval_seconds)))),
    ]
    if confirm:
        args.append("--confirm")
    if dry_run:
        args.append("--dry-run")
    return _json(await asyncio.to_thread(_run, args, _UPLOAD_TIMEOUT))


async def bili_loop_reset(what: str = "counters") -> str:
    """重置自循环状态：counters / seen / stop / all。"""
    return _json(await asyncio.to_thread(_run, ["loop", "reset", "--what", what or "counters"]))


async def bili_loop_model_test() -> str:
    """用一句短提示测试工作模型连通性（不执行任何 B 站写操作）。"""
    return _json(await asyncio.to_thread(_run, ["loop", "model-test"], 90))


def setup(ctx: PluginContext) -> None:
    ctx.tool("bili_auth_status", bili_auth_status, description="查看 B 站登录状态")
    ctx.tool("bili_auth_qr", bili_auth_qr, description="生成 B 站扫码登录二维码（SVG）")
    ctx.tool(
        "bili_auth_poll",
        bili_auth_poll,
        description="轮询扫码结果，confirmed 时保存 Cookie",
    )
    ctx.tool("bili_auth_logout", bili_auth_logout, description="退出 B 站登录并清除本地 Cookie")
    ctx.tool(
        "bili_search",
        bili_search,
        description="按关键词搜索 B 站视频（返回标题、UP 主、播放量、时长、链接）",
    )
    ctx.tool("bili_video", bili_video, description="获取 B 站视频元数据与分P列表")
    ctx.tool("bili_subtitle", bili_subtitle, description="读取 B 站视频字幕与时间轴")
    ctx.tool("bili_playurl", bili_playurl, description="获取 B 站视频 DASH 直链")
    ctx.tool("bili_danmaku", bili_danmaku, description="读取 B 站视频弹幕")
    ctx.tool("bili_comments", bili_comments, description="读取 B 站视频评论")
    ctx.tool(
        "bili_interact",
        bili_interact,
        description="B 站写操作：like/coin/fav/follow/unfollow/share/comment/reply，必须 confirm=true",
    )
    ctx.tool(
        "bili_upload_stage",
        bili_upload_stage,
        description="投稿预检：校验视频并生成 staging 草稿（不发布）",
    )
    ctx.tool(
        "bili_upload_commit",
        bili_upload_commit,
        description="投稿发布：上传 staging 草稿，必须 confirm=true",
    )
    ctx.tool("bili_frames", bili_frames, description="用 ffmpeg 抽取视频关键帧")
    ctx.tool(
        "bili_daily_digest",
        bili_daily_digest,
        description="生成关键词视频日报（Markdown，落盘到插件数据目录）",
    )
    ctx.tool("bili_reports_list", bili_reports_list, description="列出已生成的 B 站日报")
    ctx.tool("bili_doctor", bili_doctor, description="诊断 B 站工具运行环境")
    ctx.tool("bili_feed", bili_feed, description="获取 B 站推荐视频流（rcmd/popular）")
    ctx.tool("bili_watch", bili_watch, description="上报观看心跳（写入历史），必须 confirm=true")
    ctx.tool("bili_dynamic_post", bili_dynamic_post, description="发布动态，必须 confirm=true")
    ctx.tool("bili_dynamic_list", bili_dynamic_list, description="列出最近动态")
    ctx.tool("bili_dm_sessions", bili_dm_sessions, description="列出私信会话")
    ctx.tool("bili_dm_messages", bili_dm_messages, description="读取与某人的私信消息")
    ctx.tool("bili_dm_send", bili_dm_send, description="发送私信，必须 confirm=true")
    ctx.tool("bili_dm_reply", bili_dm_reply, description="回复私信会话，必须 confirm=true")
    ctx.tool("bili_loop_status", bili_loop_status, description="查看自循环配置、计数、日志与常驻线程状态")
    ctx.tool("bili_loop_config", bili_loop_config, description="查看或更新自循环配置")
    ctx.tool("bili_loop_step", bili_loop_step, description="执行一步自循环，写操作必须 confirm=true")
    ctx.tool("bili_loop_run", bili_loop_run, description="连续执行自循环，写操作必须 confirm=true")
    ctx.tool("bili_loop_reset", bili_loop_reset, description="重置自循环状态（counters/seen/stop/all）")
    ctx.tool("bili_loop_model_test", bili_loop_model_test, description="测试工作模型（LLM）连通性")
    ctx.tool(
        "bili_loop_start",
        bili_loop_start,
        description="一键启动自循环：校验登录后启动插件内常驻后台线程（需先扫码登录）",
    )
    ctx.tool("bili_loop_stop", bili_loop_stop, description="停止自循环后台线程并关闭自循环开关")
    ctx.tool(
        "bili_loop_models",
        bili_loop_models,
        description="从 HCA（HappyClaw 宿主）拉取已配置的模型 provider 与可用模型列表",
    )
    ctx.tool(
        "bili_loop_use_model",
        bili_loop_use_model,
        description="选用 HCA 中的模型并写入自循环工作模型配置（base_url/api_key/model）",
    )
    try:
        if _read_loop_config().get("enabled") and _has_cookie():
            _runner_start()
    except Exception:  # noqa: BLE001 - never block plugin loading
        pass
