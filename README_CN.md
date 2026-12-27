<p align="center">
  <img src="docs/assets/readme-hero-zh.svg" alt="HappyClaw — 一个人、一台机器上的 AI 工作台" width="100%" />
</p>

<p align="center">
  <a href="https://www.python.org/downloads/"><img alt="Python 3.12+" src="https://img.shields.io/badge/python-3.12%2B-blue?logo=python&logoColor=white" /></a>
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-green" /></a>
  <a href="https://github.com/xkx121029/HappyClaw/releases"><img alt="Version" src="https://img.shields.io/badge/version-1.0.3b5-orange" /></a>
  <a href="https://github.com/astral-sh/ruff"><img alt="Code style: ruff" src="https://img.shields.io/badge/code%20style-ruff-000000?logo=ruff&logoColor=white" /></a>
</p>

<p align="center">
  <a href="#-快速开始">快速开始</a> ·
  <a href="#-能做什么">能做什么</a> ·
  <a href="#-web-控制台">控制台</a> ·
  <a href="#-架构">架构</a> ·
  <a href="#-安装">安装</a> ·
  <a href="#-数据目录与备份">数据与备份</a> ·
  <a href="#-手机与设备">手机</a> ·
  <a href="#-cli-速查">CLI</a>
</p>

<p align="center">
  <a href="README.md">English</a> · <b>中文</b>
</p>

---

> **基于上游开源项目修改。** HappyClaw 在上游项目（MIT）的基础上修改而来，产品形态收敛为**一个人、一台机器**：没有账号体系，没有登录页，没有邀请、角色与多租户部署。旧版安装的命令、数据目录与环境变量会在首次启动时自动转换为 HappyClaw 的命名，无需手工迁移。[查看上游说明 →](#-与上游项目的关系)

**HappyClaw** 是给个人使用的本地 AI 工作台。装好、启动、打开浏览器，就是以本机使用者的身份在工作：不需要注册，不需要密码，也没有队友要邀请。

同一个 Python 进程同时提供 Web 控制台、CLI、IM 通道与定时任务；状态集中在一个控制面数据库，所有工作区文件都留在自己的主目录下。围绕这套内核，日常真正会用到的入口有四组：

- **主页**：把等你处理的事收进一个收件箱，并实时显示专家在做什么。
- **宝**：一个可以改名的助手，负责把活派给对的专家或项目，再把结果带回来。
- **专家**：多个智能体，每个拥有独立的模型、工作区、技能、通道与定时任务。
- **SOLO / 工作台**：面向「完成一次改动」的工作区，以及终端、浏览器、桌面与手机的操控面。

## 🚀 快速开始

> Windows 优先的 5 分钟上手见 [docs/quickstart.md](docs/quickstart.md)。

<p align="center">
  <img src="docs/assets/readme-flow-zh.svg" alt="安装、启动、打开 http://127.0.0.1:8088、配置模型" width="100%" />
</p>

**Windows（PowerShell）**

```powershell
irm https://raw.githubusercontent.com/xkx121029/HappyClaw/main/scripts/install.ps1 | iex
happyclaw run
```

**macOS / Linux**

```bash
curl -fsSL https://raw.githubusercontent.com/xkx121029/HappyClaw/main/scripts/install.sh | bash
happyclaw run
```

打开 **http://127.0.0.1:8088**。首次启动会自动创建本机使用者，直接落在**主页**。剩下要做的只有一件事：在「模型配置」里配好模型；专家能开口之后，控制台其余部分就都通了。

## ✨ 能做什么

<p align="center">
  <img src="docs/assets/readme-features-zh.svg" alt="HappyClaw 能力：本机对话、多专家、AgentTeams、连接器、知识库、插件、ACP、终端/浏览器/桌面、定时任务" width="100%" />
</p>

- **一个等你的主页。** 主页把手机配对请求、跑到一半卡住的问题与审批、宝已完成或失败的任务收进同一个收件箱。批准、回答、确认都在原地完成，处理过的行不会消失。未读按条目记录，打开页面不代表全部已读。半圆活动核心实时显示哪些会话正在运行。
- **宝，负责派活。** 宝是一个页面，不是又一条对话：每次请求都会先路由到某个专家（或某个项目），再派发、跟进，最后连同决策、原因与结果一起回报。`/bao` 跨项目统筹，`/bao?project=…` 只处理该项目内的事。团队成员不会出现在直接派发目标里。
- **专家、团队与项目。** 每个专家有自己的工作区、模型、技能、通道与定时任务。**AgentTeams（Beta）** 增加一个协调者，调度多位专家处理需要多视角的任务——见 [docs/expert-teams.md](docs/expert-teams.md)。项目把会话绑定到项目自己的目录，而不是专家私有目录。
- **快速对话。** 固定在侧栏一级的入口，用默认专家开一段不绑定工作区的对话——不看文件、不选项目，只问问题。
- **SOLO 工作台。** 可拖拽的三栏——会话栏、对话、编辑器——配终端、文件树、浏览器面板、计划面板与 diff 抽屉，一次改动可以在同一页里做完。
- **工作台与操控。** 终端 AI+（浏览器内 Shell）、浏览器 AI+（Chromium 自动化、截图、远程浏览）、云主机，跨 Linux / Windows / macOS 的远程桌面，以及手机设备直连（截图、点击、滑动）与手机配对。
- **通道与连接器。** 网页对话之外，IM 侧支持飞书、钉钉、QQ、微信、企业微信、Telegram、Discord；通过 OAuth 与 MCP 接入腾讯文档、腾讯会议、Notion、滴答清单以及飞书 / 企微 CLI——见 [docs/connectors.md](docs/connectors.md)。
- **知识、技能与插件。** 对本地文档做 RAG 检索，可复用的技能包，按专家开关技能与工具，MBTI 人格与子智能体；插件市场把 HappyClaw 源与 DSH 源分成两个独立列表。
- **自动化。** 用自然语言或 Cron 表达式创建任务；ACP 把外部编程 Agent Runner 接进来；云端协同管理桥接节点——都在同一个控制台里。

## 🖥️ Web 控制台

`happyclaw run` 启动后访问 **http://127.0.0.1:8088**：

| 页面 | 作用 |
|------|------|
| **主页** | 配对请求、待答问题 / 待批操作与宝任务结果的收件箱；实时活动核心；会话快捷菜单 |
| **对话** | 与专家实时聊天；附件、工具调用、流式回复、绑定项目的会话 |
| **快速对话** | 不绑定工作区，用默认专家随手问一句 |
| **宝** | 跨专家、跨项目路由、派发与跟进任务 |
| **SOLO 模式** | 完成一次完整改动：会话、对话、编辑器、终端、文件树、浏览器、计划与 diff |
| **专家** | 我的专家、我的团队与专家市场；模型、工作区与 MBTI 人格 |
| **自动化** | 可视化定时任务、立即运行与执行记录 |
| **个性化** | 当前专家的技能、子智能体、工具、插件、MBTI 与记忆 |
| **通道** | IM 平台配置与 Webhook 接入 |
| **模型配置** | 对话、向量、生成、语音、搜索与决策模型 |
| **Token 统计** | 消耗总览，按渠道与会话拆分 |
| **手机会话 / 手机控制 / 手机信息** | 手机侧会话列表、已配对设备、设备状态与 Today 数据 |
| **连接器** | OAuth 应用与 MCP 网关 |
| **技能包** | 安装、挂载与复制可复用的技能包 |
| **知识库** | 文档语料与语义检索 |
| **云端协同** | 远程桥接节点 |
| **工作台** | 终端 AI+、浏览器 AI+ 与云主机 |
| **远程桌面** | 服务器桌面、设备直连与手机配对 |
| **ACP 协作** | 出站编程 Agent Runner |
| **存储管理** | 供专家使用的对象存储与沙箱后端 |
| **插件管理** | 已安装插件、HappyClaw 市场与 DSH 源 |
| **安全防护** | 工具护栏规则与审计 |
| **应用设置** | 更新、环境变量与高级选项 |

宝与 SOLO 也固定在分组导航之上。侧栏本身可自定义：分组、顺序与显隐按本机保存。

### 界面一览

<p align="center">
  <img src="docs/assets/use-02-chat.png" alt="对话：流式回复、工具调用与附件" width="49%" />
  <img src="docs/assets/use-03-agent.png" alt="专家：每个专家独立的模型、工作区、技能与定时任务" width="49%" />
</p>
<p align="center">
  <img src="docs/assets/use-05-cron.png" alt="自动化：可视化定时任务与执行记录" width="49%" />
  <img src="docs/assets/use-08-browser-ai.png" alt="浏览器 AI+：Chromium 自动化与截图" width="49%" />
</p>

<p align="center"><sub>对话 · 专家 · 自动化 · 浏览器 AI+ —— 截图可能略滞后于当前构建。</sub></p>

交互式 API 文档默认关闭；在 `config.json` 中设置 `"enable_api_docs": true` 后访问 `/api/docs`。

## 🧠 架构

<p align="center">
  <img src="docs/assets/readme-architecture.svg" alt="单个 Python 进程：入口层、FastAPI API 层、领域层、happyclaw-harness 与 happyclaw-gateway、SQLite/PostgreSQL 存储" width="100%" />
</p>

整个栈就是一个进程。`HappyClawServer.start()` 按依赖顺序装配运行时树并挂载 FastAPI/uvicorn；没有独立 worker，没有外部队列，除了你自己配置的模型供应商之外不需要任何外部服务。配置、会话历史、工作区与凭据都在 `~/.happyclaw/`。

<p align="center">
  <img src="docs/assets/readme-lifecycle-zh.svg" alt="一次对话的完整链路：你 → FastAPI → AgentManager → Harness → 模型，再把流式 token、工具调用与 HITL 审批返回" width="100%" />
</p>

<details>
<summary><b>仓库结构</b></summary>

```text
src/happyclaw/
  config.py    环境变量配置
  launch.py    HappyClawServer 启动 + uvicorn
  infra/       业务核心（agents、gateway/process、control、cron、db、plugins、dsh …）
  api/         HTTP 层 — FastAPI 路由、WebSocket 与 SSE
  cli/         CLI 层 — Click 命令
  dashboard/   构建后的 React SPA（wheel 产物）

dashboard/     前端源码（React + Vite + TypeScript）— 在此编辑，运行 make build-frontend
desktop/       Electron 桌面壳与便携包
docker/        Docker Compose、入口脚本、构建脚本
docs/          使用与架构文档
scripts/       安装、发布与打包脚本
tests/         unit/ + integration/
vendor/        随仓库分发的 happyclaw 依赖 wheel
```

</details>

完整说明见 [docs/architecture.md](docs/architecture.md)。

### 融合后端（最终形态）

Python 与 Rust 已合并为**单一后端**，位于本仓库内：Rust 宿主 `rust-host/`（二进制 `hc`）负责 HTTP/WS、认证、SQLite 控制面与进程监管；Python 保留为智能核，以 sidecar 形态运行（`python -m happyclaw.infra.sidecar`，NDJSON v1：`request`/`response`/`chunk`/`cancel`，另有 `--health`），复用本仓库的 `AgentManager`，工具、记忆、IM 与浏览器行为完全一致。

- **默认入口**：`happyclaw-launcher`（`tools/happyclaw-launcher`）按 `HAPPYCLAW_HOST` 选择后端——默认 `rust` 启动 `hc run --pipeline sidecar`，`python` 时启动 Python 宿主；`hc` 在 `HAPPYCLAW_HOST=python` 下以退出码 3 拒绝运行，launcher 自动回退 Python 宿主（同一 home、零数据迁移）。
- **开发**：`make dev-backend` / `make dev` 走融合入口（首次自动构建 `hc` 与 launcher）；`make run-fused` 单独启动，`make run-rust` 仍用于 echo 管线冒烟。
- **另一种管线**：`--pipeline native` 完全在 Rust 内完成（OpenAI 兼容 / Anthropic 流式、工具循环、HITL），范围限于浏览器对话；IM、知识库检索、插件与浏览器/桌面/PTY 执行仍走 sidecar / Python。
- **能力边界**：仅 Python 侧实现的能力在 Rust 宿主返回明确的 `501 HOST_NOT_IMPLEMENTED` 或真实空态，不伪造数据。

sidecar 契约：`src/happyclaw/infra/sidecar/{protocol,runtime,app}.py`。合并与验证记录见 `rust-host/docs/merge-plan.md`、`rust-host/docs/stage2-verification.md`、`rust-host/docs/stage3-verification.md`。

## 📦 安装

| 方式 | 平台 | 命令 |
|------|------|------|
| 一键脚本 | macOS / Linux | `curl -fsSL https://raw.githubusercontent.com/xkx121029/HappyClaw/main/scripts/install.sh \| bash` |
| 一键脚本 | Windows | `irm https://raw.githubusercontent.com/xkx121029/HappyClaw/main/scripts/install.ps1 \| iex` |
| 仓库内脚本 | macOS / Linux | `bash scripts/install.sh` |
| 仓库内脚本 | Windows | `powershell -ExecutionPolicy Bypass -File scripts/install.ps1` |
| PyPI | 全平台 | `pip install happyclaw` |
| Docker | 全平台 | `docker compose -f docker/docker-compose.yml up -d --build` |

安装脚本把运行环境放在 `~/.happyclaw/venv`，并在 `~/.happyclaw/bin/happyclaw` 生成命令入口，不改动系统 Python。安装完成后请打开新终端，让 `happyclaw` 进入 `PATH`。

可选组件：

```bash
# 浏览器自动化需要 Playwright Chromium（系统已有 Chrome/Chromium 时跳过）
bash scripts/install.sh --extras browser
```

安装选项（`--version`、`--from-source`；`--mirror` 仅 Unix 脚本提供）见 [scripts/README.md](scripts/README.md)。

### 独立后端包

`make package-backend` 先构建前端，再用 PyInstaller 打出 **onedir** 形态的 `dist/backend/happyclaw/`，目标机器不需要装 Python。因为 SPA 会被打进包里，打包每次都会强制重建前端——只改前端也必须重新打包。

### Docker

```bash
docker compose -f docker/docker-compose.yml up -d --build
# 打开 http://localhost:8088
```

单人模式下 Docker 不需要预置管理员密码。容器首次启动会初始化数据库并自动绑定本机使用者，数据保存在 `/data/.happyclaw`。完整说明见 [docker/README.md](docker/README.md)。

### 升级

```bash
happyclaw update          # 只替换程序，~/.happyclaw/ 下的数据保留
happyclaw upgrade         # 一次性数据迁移：专家工作区转为项目
```

`happyclaw update` 只替换程序本体，`~/.happyclaw/` 下的数据库、工作区、密钥与 `config.json` 都会保留；数据库结构在下次启动时自动迁移。升级前建议先执行 `happyclaw backup create`。

## ⚙️ 配置模型

模型按专家配置，也可以在「模型配置」中统一管理（对话、向量、生成、语音、搜索与决策模型）。

```bash
happyclaw models              # 供应商预设与模型解析
happyclaw provider list       # 已配置供应商
happyclaw provider --help     # 供应商增删改查
```

支持 OpenAI 兼容 API、Anthropic、AWS Bedrock、DashScope（通义千问）与本地 Ollama。新增供应商时填写 Base URL 与 API Key，勾选模型后点「测试连接」，通过再保存。Ollama 连接本机守护进程，无需 API Key；回环地址会自动绕过系统代理。

常用命令：

```bash
happyclaw agent list                 # 专家列表
happyclaw agent create               # 新建专家
happyclaw channel list               # IM 通道
happyclaw skills list --agent main   # 技能
happyclaw cron list                  # 定时任务
```

环境变量与 `config.json` 的完整字段见 [docs/configuration.md](docs/configuration.md)。

## 📁 数据目录与备份

```text
~/.happyclaw/                      ← 安装与数据根目录
├── config.json                    # 进程配置（端口、TLS、数据库等）
├── env                            # 可选环境变量（API Key 等）
├── happyclaw.db                   # SQLite 控制面
├── agents/<agent_id>/             # 各专家工作区（SOUL.md、skills、文件）
├── projects/<project_id>/         # 控制台创建的项目根目录
├── sessions/<thread_id>/          # 未归属项目的会话独立目录
├── skill-packages/                # 已安装技能包内容
├── knowledge/                     # 知识库文件
├── plugins/                       # 从 HappyClaw 市场安装的插件
├── market/dsh/<plugin>/           # 从 DSH 源安装的插件
├── security/tool_guard/           # Shell 命令允许/拒绝规则
├── ssl/                           # TLS 证书与 ACME 账户密钥
├── secrets/                       # 腾讯云授权缓存（cloud/、cloud.key）
├── connector-cli/                 # 连接器 CLI 的隔离配置目录
├── avatars/                       # 上传的头像（专家、知识库等）
├── backups/                       # happyclaw backup create 生成的归档
├── logs/                          # 运行日志（按天轮转）
├── venv/                          # 安装脚本创建的 Python 环境
└── bin/happyclaw                  # 命令入口
```

数据目录可用 `HAPPYCLAW_HOME` 整体改到其他磁盘。

### 备份与恢复

```bash
happyclaw backup create              # 生成归档（数据库 + 工作区 + 配置）
happyclaw backup restore <归档文件>   # 恢复到 ~/.happyclaw
happyclaw backup auto status         # 自动备份配置
happyclaw backup auto run            # 立即执行一次自动备份
```

自动备份默认**关闭**（`backup.auto_enabled`）。开启后在 `happyclaw run` 进程内每天 04:00 执行，默认保留 7 份；只清理 `happyclaw-auto-backup-*` 旧归档，不会删除手动备份。

> 命令行归档默认不含聊天历史，完整迁移时使用 `--include-chats`；自动备份与托盘「立即备份」默认包含会话（`backup.include_chats: true`）。SQLite 与 PostgreSQL 的备份不能跨引擎互恢，恢复前请确认运行中的数据库引擎与备份一致。

换机、回退的逐步命令见 [docs/migration-and-restore.md](docs/migration-and-restore.md)。

## 📖 CLI 速查

| 命令 | 说明 |
|------|------|
| `happyclaw init` | 初始化 `~/.happyclaw/`（数据库与运行目录） |
| `happyclaw run` | 前台启动服务 |
| `happyclaw service start` | 注册并启动系统服务（systemd / launchd） |
| `happyclaw agent` | 创建、列出、启停专家 |
| `happyclaw channel` | 安装与管理 IM 通道 |
| `happyclaw chats` | 会话列表与交互式对话 |
| `happyclaw acp` | 为 IDE 提供 stdio ACP 服务 |
| `happyclaw cron` | 管理定时任务 |
| `happyclaw models` / `happyclaw provider` | 供应商预设、模型解析与凭据 |
| `happyclaw skills` | 按专家启用/禁用技能 |
| `happyclaw plugin` | 安装与管理第三方插件 |
| `happyclaw backup` | 创建与恢复备份 |
| `happyclaw migrate` | 把 OpenClaw / Hermes Agent 配置迁入一个专家 |
| `happyclaw upgrade` | 把专家工作区转为项目，保留历史 |
| `happyclaw bridge` | 管理远程桥接节点 |
| `happyclaw cloud` | 腾讯云凭据桥（`tccli` 导入） |
| `happyclaw memory` | 记忆维护（备份与瘦身） |
| `happyclaw update` | 检查并安装更新 |
| `happyclaw selfcheck` | 导入 Agent 栈并编译一张一次性图，用于打包自检 |
| `happyclaw version` | 查看已安装版本 |
| `happyclaw completion` | Shell 补全 |
| `happyclaw config` | CLI 默认值（固定用户 / 专家） |
| `happyclaw clean` | 清理 CLI 状态或清空 `~/.happyclaw/` |

> `happyclaw user`、`happyclaw admin`、`happyclaw captcha` 继承自上游引擎，仅为兼容保留；在单人版本中不参与访问控制。

完整参数见 [docs/cli.md](docs/cli.md)。

## 📱 手机与设备

两件事，都从同一个控制台进入：

- **手机访问**：在「应用设置 → 手机访问」把监听地址从 `127.0.0.1` 切到局域网地址，手机浏览器即可打开同一套控制台，同时生成访问令牌。监听地址与令牌的改动在重启后生效，页面会明确提示并提供重启入口。注意这会把服务暴露到局域网，请自行确认网络环境。
- **移动端界面**：手机访问 `/m` 会得到独立的移动端布局，底部导航为首页、快速对话、对话、宝、专家、我的，不复用桌面栅格；可以添加到主屏幕作为独立应用打开。用手机浏览器访问网页端不需要配对。
- **设备直连**：手机 App 可用「地址 + 配对码」与本机配对。请求会出现在**主页**与**远程桌面 → 手机配对**；同意后这台手机即可与 HappyClaw 收发消息。配对后「远程桌面 → 设备直连」可截图、点击、滑动设备，「手机信息」显示设备状态与 Today 快照（应用、通知、日历），通知与日历权限按项授权。

## 🛠️ 开发

**前置条件：** Python 3.12+、Node 18+、[uv](https://docs.astral.sh/uv/)

```bash
# 后端
make install
make all                   # format + lint + typecheck + test

# 前端（另开终端）
make dev-frontend          # Vite 开发服务器 :5173
make build-frontend        # 生产构建 → src/happyclaw/dashboard/
```

单独执行：`make test`、`make test-fast`、`make lint`、`make typecheck`、`make format`、`make lint-frontend`、`make typecheck-frontend`。发布前检查见 [docs/RELEASE-CHECKLIST.md](docs/RELEASE-CHECKLIST.md)。`desktop/` 下的 Electron 桌面壳是独立的 pnpm 包。

## 🔒 安全与隐私

- **本地优先**：配置、对话、工作区与凭据都在 `~/.happyclaw/`。
- **本机边界**：默认只监听 `127.0.0.1`；暴露到局域网需要显式打开手机访问或改 `--host`。
- **工具护栏**：高风险工具与 Shell 命令按 `~/.happyclaw/security/tool_guard/` 规则审批，执行前在主页可见。
- **设备权限**：已配对手机的通知、应用列表与日历访问按项授权，支持白 / 黑名单。
- **无厂商锁定**：模型供应商、存储后端与 IM 通道都可替换。

## 🧬 与上游项目的关系

HappyClaw 在上游开源项目基础上做了产品化修改，不是重写。Agent 运行时、网关、API 与插件/技能体系沿用上游引擎，这个仓库改变的是围绕它的产品形态。

| | 上游项目 | 本仓库 |
|---|---|---|
| 定位 | 面向多用户 / 团队的自托管助手 | 单人、单进程、单机 |
| 账号 | 注册、登录、邀请、角色、JWT | 无登录面；首次启动创建本机使用者 |
| 品牌 | 上游品牌 | HappyClaw（安装脚本、控制台、文档） |
| 引擎契约 | 上游命令、数据目录、环境变量、`/api` | HappyClaw 命名，旧版数据自动转换 |
| 许可 | MIT | MIT |

**本版本改了什么**

- 文档改写为「启动即工作」：删除登录、团队、权限与多租户部署章节。
- 安装脚本、Docker 元数据、控制台与 CLI 帮助文案统一为 HappyClaw。
- 旧账号表、`/api/auth/*` 端点与相关元数据字段保留在 schema 中，但不再参与访问控制。
- 上游团队时期的文档与部分内部模块名仍可能出现 HappyClaw，请按历史背景理解。

**保持不变的部分**

- `happyclaw` CLI、`~/.happyclaw/` 数据目录、`HAPPYCLAW_*` 环境变量与 PyPI 包名。
- Agent 运行时（`happyclaw-harness`）、IM 网关（`happyclaw-gateway`）、REST/WS API、连接器、ACP、知识库、插件与定时任务。
- 数据与备份格式，上游安装可以直接在本仓库上升级。

单人化改造的变更记录见 [CHANGELOG.md](CHANGELOG.md)。

## ❓ 常见问题

**打不开 http://127.0.0.1:8088？**
确认 `happyclaw run` 仍在运行且终端没有报错；改过端口就用实际端口访问。首次启动还要创建数据目录，给它几秒钟。

**需要登录吗？**
不需要。没有登录页与账号体系，启动后直接以本机使用者身份进入。

**对话、快速对话、宝、SOLO 有什么区别？**
对话是绑定到专家（通常还有工作区）的会话；快速对话是同一个专家但不启用工作区；宝自己不回答，负责把请求路由给某个专家或项目、派发并回报；SOLO 是完成一次代码或文件改动的三栏工作区。

**怎么在手机上打开控制台？**
打开「应用设置 → 手机访问」并重启，然后用页面给出的局域网地址访问；或者安装手机 App 用配对码配对。配对只用于设备连接链路，同一网络下用浏览器直接访问不需要配对。

**模型测试连接失败？**
检查 API Key、Base URL、网络连通性与账户配额；本地模型确认 Ollama 已在运行。

**数据在哪里？怎么迁移到新机器？**
全部在 `~/.happyclaw/`。用 `happyclaw backup create --include-chats -o <路径>` 生成归档，把归档拷到新机器后执行 `happyclaw backup restore <归档> --yes`。完整步骤与回退方式见 [docs/migration-and-restore.md](docs/migration-and-restore.md)。

**忘记端口或被别的程序占用？**
换端口启动：`happyclaw run --port 8090`；或修改 `~/.happyclaw/config.json` 的 `port`。

更多问题与排障见 [docs/user-guide.md](docs/user-guide.md)。

## 🤝 参与贡献

1. Fork 本仓库
2. 创建功能分支（`git checkout -b feature/amazing-feature`）
3. 提交前运行 `make all`
4. 发起 Pull Request

完整指南见 [CONTRIBUTING.md](CONTRIBUTING.md)，安全问题见 [SECURITY.md](SECURITY.md)，模块边界见 [AGENTS.md](AGENTS.md)。

## 📋 更新日志

详见 [CHANGELOG.md](CHANGELOG.md)。

## 📄 许可证与致谢

本项目采用 [MIT License](LICENSE)。

HappyClaw 在上游开源项目（MIT）基础上修改而来，并依赖其 `happyclaw-harness`（LangGraph 对话运行时）与 `happyclaw-gateway`（IM 通道管线）。感谢上游维护者，以及本项目所组装的 FastAPI、React 与 Ant Design 社区。

**形象素材**：特别感谢 [@blessonism](https://github.com/blessonism) 的 [grok-icon-study](https://github.com/blessonism/grok-icon-study) 项目，为 HappyClaw 提供了角色形象。

---

<p align="center">
  <img src="docs/assets/happyclaw-logo.svg" alt="HappyClaw" width="220" />
</p>
<p align="center"><sub>HappyClaw · MIT · <a href="#-快速开始">回到顶部 ↑</a> · <a href="README.md">English</a></sub></p>
