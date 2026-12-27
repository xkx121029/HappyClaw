# Agentic Workflow：Orca + OpenHands 深度整合

本文说明 HappyClaw 仓库如何把 **Orca**（并行 worktree 编排）与 **OpenHands**（自治单任务闭环）
作为一等公民的开发能力整合进来，共享同一套验收契约与项目约定。

## 分工

| 工具 | 角色 | 在本仓库的落点 |
|---|---|---|
| **Orca** | 并行编排台：多个 CLI Agent 各占一个 git worktree，并排 diff、统一验收 | `.worktrees/` + `tools/agentic/orchestrate.py` + `tools/agentic/tasks.json` |
| **OpenHands** | 自治单任务：给定边界清晰的任务，跑门禁自循环到绿 | `AGENTS.md` + `.agents/skills/` + `tools/agentic/agent_gate.py` |
| **CI / 本地 hooks** | 权威合并门禁（Linux + Windows） | `.github/workflows/ci.yml` + `.githooks/pre-commit` |

两者不重复造轮子：**都收敛到 `agent_gate.py` 与 `.agents/skills/`**。同一个任务可以先在
Orca 里并行对比多个 Agent 的解法，也可以直接交给 OpenHands 自治完成，验收标准完全一致。

## 共享验收契约（核心）

`tools/agentic/agent_gate.py` 把 Makefile / AGENTS.md §6 的真实 ship bar 封装为只读、
可选范围、机器可读的统一入口：

```bash
python tools/agentic/agent_gate.py all        # 全栈（后端 + 前端 + i18n）
python tools/agentic/agent_gate.py quick      # 快速反馈（pytest-fast，跳过全量 pytest）
python tools/agentic/agent_gate.py backend    # ruff + mypy + pytest
python tools/agentic/agent_gate.py frontend   # tsc + eslint + prettier + vitest
python tools/agentic/agent_gate.py i18n       # zh/en 文案 parity
python tools/agentic/agent_gate.py all --json # Agent 可解析的结构化结果
python tools/agentic/agent_gate.py backend --only ruff-check,ruff-format
```

Makefile 等价入口：`make agent-gate SCOPE=frontend`、`make agent-gate-json SCOPE=all`。
退出码 `0` 全绿、`1` 有失败、`2` 参数/工具链错误。Agent 应基于退出码或 JSON 摘要自循环，
**不要放宽 lint/类型检查或跳过 hooks 来变绿**。

## OpenHands 整合

OpenHands 原生读取仓库根目录 `AGENTS.md` 作为常驻上下文，并按 Agent Skills 规范加载
`.agents/skills/<name>/SKILL.md`（`name` / `description` / `triggers` / `paths` frontmatter）：

- `happyclaw-verify` — 触发词 `verify` / `lint` / `验收` 等，强制走统一 gate
- `happyclaw-architecture` — 路径触发 `src/happyclaw/**/*.py`、`dashboard/next/src/**`，注入模块边界与 workspace I/O 约束
- `happyclaw-migration` — 路径触发迁移相关文件，注入迁移不变量
- `happyclaw-frontend-parity` — 路径触发 `dashboard/next/src/api|pages`，给出契约差异补齐流程

使用方式：在 OpenHands 中打开本仓库，从 `tools/agentic/tasks.json` 挑一个 `isolation: single`
或直接指定任务，让它按 `acceptance` 命令跑 `agent_gate.py` 自循环。修改 skill 后需开启新会话以重建技能目录。

## Orca 并行编排整合

Orca 以原生 `git worktree` 为每个 CLI Agent 切出独立工位，本仓库提供可复用的编排脚手架：

```bash
python tools/agentic/orchestrate.py list                    # 列出所有 worktree（JSON）
python tools/agentic/orchestrate.py create api-admin        # 建 .worktrees/api-admin + agent/api-admin 分支
python tools/agentic/orchestrate.py status api-admin        # 查看该工位改动
python tools/agentic/orchestrate.py remove api-admin        # 清理（有未提交改动时拒绝，除非 --force）
make agent-wt-create NAME=api-admin BASE=refactor/backend-rewrite
```

在 Orca 中打开主仓库后，为每个 worktree 建一个 workspace，分别启动 Claude Code / Codex /
OpenCode 等 CLI Agent；每个工位运行 `python tools/agentic/agent_gate.py quick` 自检，最后在
Orca 的 diff 视图里并排审查再合并。

- 任务板 `tools/agentic/tasks.json` 给出了低耦合、可并行、带明确验收命令的候选任务
  （如按 `/admin`、`/agents`、`/auth`、`/knowledge-bases` 分组补齐 API parity）。
- 桌面端 / 移动端配套能力（Orca Bots、Quick Commands、远程 SSH/VM）由 Orca 客户端提供，
  不写入仓库配置；可把下面的 `make agent-gate` / `orchestrate.py` 命令保存为 Quick Commands。

## 安全边界

- **worktree 不是安全沙箱**：`dashboard/NUL`、`.env*`、真实 `~/.happyclaw` 数据落在同一文件系统。
  Orca 默认带 `--dangerously-skip-permissions` / `--yolo`，处理含密钥或用户数据的任务时务必切回 Manual 确认。
- `orchestrate.py` 的 `create` 拒绝覆盖已有工位、拒绝非法名称；`remove` 默认拒绝脏工位，仅 `--force` 强删。
- `.venv/`、`node_modules/`、`rust-host/target/` 会被多个 worktree 分摊磁盘，注意容量与额度账。
- `dashboard/NUL` 是 Windows 保留名垃圾文件，已加入 `.gitignore`，任何脚本都不要读取或提交它。

## 上游运行时（真实代码，隔离安装）

Orca 与 OpenHands 的**上游源码体积巨大**（Orca ≈ 5.9 GB、OpenHands ≈ 758 MB），且
OpenHands CLI 固定 Python 3.12（本仓库 venv 为 3.13）。把它们整仓 vendor 进主仓库会撑爆
git 历史、拖垮 CI、引发依赖冲突。因此采用**官方发行物 + 隔离运行时 + 版本清单**的方式把
真实可执行代码接入项目，全部落在 gitignore 的 `.tools/` 下，可一键复现：

| 项目 | 发行形态 | 固定版本 | 安装位置 | 清单 |
|---|---|---|---|---|
| OpenHands | PyPI `openhands` CLI | `openhands==1.16.0` (Py 3.12) | `.tools/openhands-venv` | `tools/agentic/upstream/manifest.json` |
| Orca | 桌面 IDE 安装包 | latest stable | 系统桌面应用 | 同上 |

```bash
python tools/agentic/bootstrap.py status            # 查看两个工具就绪状态
python tools/agentic/bootstrap.py install-openhands # 隔离安装 OpenHands CLI
python tools/agentic/bootstrap.py check-orca        # Orca 安装指引
python tools/agentic/run.py openhands               # 打印启动命令 + 验收约定
python tools/agentic/run.py orca                    # 打印 Orca 并行工作流
make agent-bootstrap                                # 等价入口
```

OpenHands CLI 首次运行需在 `~/.openhands/agent_settings.json` 配置 LLM（密钥不入库）。
官方已宣布 CLI 进入维护模式、主推 Agent Canvas（npm/Docker）；本项目保留 CLI 作为最轻的
自治入口，但同一套 `agent_gate.py` + `.agents/skills/` 契约对 Agent Canvas 同样适用。
`bootstrap.py` 与 `run.py` 只打印命令、不代为启动交互式/TUI 进程，避免自动化环境挂起。

## 与现有门禁的关系

`make all`（format-all + lint + typecheck + test）与 `make precommit` 保持不变，仍是 git hook
与 CI 的权威门禁。`agent_gate.py` 是**面向 Agent 的只读验证层**，命令集合与之一致，但不在
验证过程中改写文件（格式化写操作仍由 `make format-all` / `make precommit` 负责）。
