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
from pathlib import Path

from happyclaw_harness.plugins import PluginContext

_PLUGIN_DIR = Path(__file__).resolve().parent
_DEFAULT_TIMEOUT = 120
_UPLOAD_TIMEOUT = 580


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
    try:
        proc = subprocess.run(
            [_binary(), *args],
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=timeout,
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
    confirm: bool = False,
) -> str:
    """点赞/投币/收藏/关注/评论；写操作必须显式 confirm=true。"""
    if not confirm:
        raise RuntimeError("写操作需要 confirm=true（请先在页面上确认）")
    args = ["interact", action, bvid, "--confirm"]
    if value:
        args += ["--value", value]
    if uid:
        args += ["--uid", str(int(uid))]
    if folder_id:
        args += ["--folder-id", str(int(folder_id))]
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
        description="B 站写操作：like/coin/fav/follow/comment，必须 confirm=true",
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
