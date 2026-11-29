# B站工具箱

HappyClaw 原生插件。搜索、视频详情、字幕、弹幕、评论、抽帧、互动、日报与两阶段投稿，
网络请求、WBI 签名、解析和上传全部由 Rust 实现（`rust/`），本插件只做宿主适配。

## 能力

| 工具 | 说明 |
| --- | --- |
| `bili_auth_status` / `bili_auth_qr` / `bili_auth_poll` / `bili_auth_logout` | 扫码登录与 Cookie 管理 |
| `bili_search` | 关键词搜索（总排行/播放/最新/弹幕/收藏） |
| `bili_video` | 视频元数据与分P列表 |
| `bili_subtitle` | 字幕轨与逐句时间轴 |
| `bili_playurl` | DASH 视频/音频直链 |
| `bili_danmaku` | 弹幕（时间、颜色、文本） |
| `bili_comments` | 一级评论 |
| `bili_interact` | 点赞/投币/收藏/关注/评论（必须 `confirm=true`） |
| `bili_upload_stage` / `bili_upload_commit` | 投稿预检 + 确认发布，24h staging、幂等 |
| `bili_frames` | ffmpeg 抽帧 |
| `bili_daily_digest` / `bili_reports_list` | 关键词日报与历史 |
| `bili_doctor` | 数据目录 / Cookie / ffmpeg 诊断 |

侧栏新增顶级「B站」分区，包含工作台、日报、互动、投稿、账号 5 个页面。

## 运行要求

- 视频抽帧需要系统 `ffmpeg`（其余功能不依赖）。
- 登录：账号页扫码；Cookie 保存在插件数据目录 `plugin-data/bilibili-tool/credentials.json`。
- 投稿演练：设置 `BILI_DRY_RUN=1` 后提交会完整校验并模拟，不向 Bilibili 发起写请求。
- 大文件：浏览器上传受宿主 `max_upload_mb`（默认 100 MB）限制；投稿页可改填
  **本机绝对路径** 绕过该限制，Rust 侧上限 8 GB，也可直接用 CLI
  `bili upload stage --file <path>`。

## 构建

```bash
cd rust
cargo build --release -p bili-cli
```

把产物放到 `bin/`（Windows 为 `bili.exe`，其他平台为 `bili`）：

```bash
python ../../scripts/packaging/build_bilibili_plugin.py
```

也可以用 `HAPPYCLAW_BILI_BIN` 指向自行编译的二进制。

## 数据目录

优先级：`HAPPYCLAW_BILI_DATA_DIR` → `$HAPPYCLAW_HOME/plugin-data/bilibili-tool` → `~/.happyclaw/plugin-data/bilibili-tool`。

```
credentials.json   # Cookie（0600，尽量）
wbi-cache.json     # WBI 密钥缓存
reports/           # 日报 YYYY-MM-DD.md + index.json
staging/           # 投稿草稿与暂存视频（24h）
frames/            # 抽帧图片
```

## 合规

请遵守 Bilibili 社区规范与接口频率限制。互动与投稿都需要你在界面上二次确认，
插件不会自动执行写操作。
