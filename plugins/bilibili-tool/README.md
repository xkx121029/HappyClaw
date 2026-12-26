# B站工具箱

HappyClaw 原生插件。搜索、视频详情、字幕、弹幕、评论、抽帧、互动、日报、两阶段投稿，
以及推荐流、动态、私信与自循环，网络请求、WBI 签名、解析、状态机和上传全部由 Rust 实现
（`rust/`），本插件只做宿主适配。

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
| `bili_interact` | 点赞/投币/收藏/关注/取关/分享/评论/回复评论（必须 `confirm=true`） |
| `bili_upload_stage` / `bili_upload_commit` | 投稿预检 + 确认发布，24h staging、幂等 |
| `bili_frames` | ffmpeg 抽帧 |
| `bili_daily_digest` / `bili_reports_list` | 关键词日报与历史 |
| `bili_doctor` | 数据目录 / Cookie / ffmpeg 诊断 |
| `bili_feed` | 推荐流（`rcmd` 首页推荐 / `popular` 热门） |
| `bili_watch` | 上报观看心跳（写入观看历史，必须 `confirm=true`） |
| `bili_dynamic_post` / `bili_dynamic_list` | 发布动态（文本或最多 9 张图）与查看动态 |
| `bili_dm_sessions` / `bili_dm_messages` / `bili_dm_send` / `bili_dm_reply` | 私信会话、消息、发私信、回私信 |
| `bili_loop_status` / `bili_loop_config` | 自循环状态（含后台线程状态）、策略配置 |
| `bili_loop_step` / `bili_loop_run` / `bili_loop_reset` | 执行一步 / 连续执行 / 重置状态（counters / seen / stop / all） |
| `bili_loop_model_test` | 测试工作模型（LLM）连通性 |
| `bili_loop_start` / `bili_loop_stop` | 一键启动 / 停止自循环（插件内常驻后台线程） |
| `bili_loop_models` / `bili_loop_use_model` | 从 HCA（HappyClaw 宿主）拉取模型列表 / 一键选用 |

侧栏新增顶级「B站」分区，包含 7 个页面：工作台、社区、互动、自循环、日报、投稿、账号。

## 自循环

自循环在 `bili loop` 中实现（`crates/bili-core/src/autoloop.rs`），每次 tick 最多执行一个动作，
优先级：自动回私信 → 视频循环（观看/点赞/收藏/投币/评论）→ 发动态 → 主动发私信 → 发布已暂存的投稿。

- **策略配置**：`loop/config.json`（页面可视化编辑或 `bili_loop_config` 传入 JSON patch）。
  可配置视频来源（推荐/热门/关键词搜索）、动作顺序、每日上限、评论模板、动态模板、
  私信关键词规则、主动私信名单、待发布 staging 列表。
- **工作时间**：`schedule` 支持多时间段（`windows: [{start, end}]`，可跨午夜）与生效星期
  （`weekdays: [1..7]`，空 = 每天）。时段外 tick 返回 `off_hours` 并给出下次开放时间，
  不做任何动作；`status` 会返回 `in_schedule` / `next_open` / `schedule_label`。
- **工作模型（LLM）**：`model` 为 OpenAI 兼容配置（`base_url` / `model` / `api_key` /
  `temperature` / `max_tokens` / `persona`）。启用后会：
  1. 为每个视频拼装标题、简介、数据、字幕片段、热门评论与弹幕样例，让模型决定
     `watch_seconds / like / fav / coin / comment`（评论贴合视频内容，拿不准就不评论）；
  2. 生成动态正文（没有模板也可发布）；
  3. 生成私信自动回复（失败时回退到关键词规则/默认回复）。
  未启用或模型失败时回退到模板与规则。API Key 在 `status` 中脱敏，UI 留空保存会保留已存密钥；
  也可用环境变量 `HAPPYCLAW_BILI_LLM_API_KEY` / `OPENAI_API_KEY` / `DEEPSEEK_API_KEY`，
  本地地址（localhost / 127.0.0.1）无需 Key。可用 `bili loop model-test` 或页面「测试模型」验证。
- **每日上限**：所有动作都有硬上限并强制钳制（如点赞 ≤ 100/天、评论 ≤ 20/天、动态 ≤ 10/天、
  私信 ≤ 50/天、投稿 ≤ 5/天），按 UTC+8 自然日自动清零。
- **去重与幂等**：已看视频、已回复的私信消息、已发送的动态/私信、已发布的 staging 都会记录，
  重试不会重复执行。
- **风控保护**：遇到风控（`BILI_RISK_CONTROL`）或未登录会记录 `stopped_reason` 并停止；
  动作之间默认 8 秒冷却。
- **演练**：`bili loop step --dry-run` / `bili loop run --dry-run` 只读取推荐流与私信并返回计划，
  不调用任何写接口、不改状态文件。
- **一键启动（常驻运行）**：自循环页顶部点击「一键启动」（或调用 `bili_loop_start`）后，插件会在
  当前进程内启动一个 daemon 线程，持续执行 `loop step --confirm`，并按结果休眠：动作完成按
  `min_interval_seconds`、冷却按 `retry_after`、非工作时间 30 秒、空闲 60 秒。
  启动前会校验 B 站登录；开关状态写入 `loop/config.json` 的 `enabled`，宿主重启或插件重新加载时
  若 `enabled=true` 且已登录会自动恢复。遇到风控或登录失效时线程停止并把 `enabled` 置回 `false`，
  避免宿主重启后继续操作被风控账号。点击「停止」（`bili_loop_stop`）会立即结束线程并写入 `enabled=false`。
  也仍保留 `bili_loop_run(cycles=0, confirm=true)` 的单次长跑方式（约 9 分钟）与 Agent 定时调用方式。
- **从 HCA 拉取模型**：自循环页「从 HCA 拉取模型」（`bili_loop_models`）会读取 HappyClaw 宿主
  `providers` 表中已启用、有 `base_url` 与 `api_key` 且模型可用于聊天的 provider；选择后点击
  「使用所选模型」（`bili_loop_use_model`）会把 `base_url / api_key / model` 写入自循环 `model`
  配置并自动启用，保留已有人设与温度。当前工作模型只支持 OpenAI 兼容协议（`/chat/completions`），
  `anthropic` 协议的 provider 会在列表中标记为不支持并拒绝写入。

## 运行要求

- 视频抽帧需要系统 `ffmpeg`（其余功能不依赖）。
- 登录：账号页扫码；Cookie 保存在插件数据目录 `plugin-data/bilibili-tool/credentials.json`。
  推荐流可匿名读取；动态、私信、自循环需要登录。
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
loop/config.json   # 自循环策略
loop/state.json    # 当日计数、已看视频、当前视频、最近动作
loop/activity.log  # 自循环动作日志
```

## 合规

请遵守 Bilibili 社区规范与接口频率限制。互动、动态、私信与投稿都需要你显式确认；
自循环同样需要勾选确认后才会启动，并受每日上限与冷却时间约束。请勿用于刷量、骚扰或垃圾信息。
