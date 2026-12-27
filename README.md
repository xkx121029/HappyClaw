<p align="center">
  <img src="docs/assets/readme-hero.svg" alt="HappyClaw — a single-person AI workbench on your own machine" width="100%" />
</p>

<p align="center">
  <a href="https://www.python.org/downloads/"><img alt="Python 3.12+" src="https://img.shields.io/badge/python-3.12%2B-blue?logo=python&logoColor=white" /></a>
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-green" /></a>
  <a href="https://github.com/xkx121029/HappyClaw/releases"><img alt="Version" src="https://img.shields.io/badge/version-1.0.3b5-orange" /></a>
  <a href="https://github.com/astral-sh/ruff"><img alt="Code style: ruff" src="https://img.shields.io/badge/code%20style-ruff-000000?logo=ruff&logoColor=white" /></a>
</p>

<p align="center">
  <a href="#-quick-start">Quick Start</a> ·
  <a href="#-what-you-get">What You Get</a> ·
  <a href="#-web-console">Console</a> ·
  <a href="#-architecture">Architecture</a> ·
  <a href="#-install">Install</a> ·
  <a href="#-data-directory--backups">Data & Backups</a> ·
  <a href="#-phone--devices">Phone</a> ·
  <a href="#-cli-reference">CLI</a>
</p>

<p align="center">
  <b>English</b> · <a href="README_CN.md">中文</a>
</p>

---

> **Built on an upstream open-source project.** HappyClaw is derived from the upstream project under the MIT license and reshaped into a build for **exactly one person on one machine**: no account system, no login page, no invitations, roles or multi-tenant deployment. Commands, data root and environment variables from older installs are converted automatically on first start. [See upstream notes →](#-upstream-notes)

**HappyClaw** is a local AI workbench for one person. Install it, start it, open the browser, and you are working as the local user — there is nothing to register, no password to type, and no teammate to invite.

One Python process serves the web console, the CLI, IM channels and scheduled jobs, with state in one control-plane database and every workspace file under your home directory. Around that core the product has grown into four daily surfaces:

- **Home** — an inbox of everything waiting on you, plus a live view of what the experts are doing.
- **Bao** — a named assistant that dispatches work to the right expert or project and reports back.
- **Experts** — several agents, each with its own model, workspace, skills, channels and cron jobs.
- **SOLO / Workbench** — a change-oriented workspace and the control surfaces for terminal, browser, desktop and your phone.

## 🚀 Quick Start

> A 5-minute, Windows-first walkthrough lives in [docs/quickstart.md](docs/quickstart.md).

<p align="center">
  <img src="docs/assets/readme-flow.svg" alt="Install, run, open http://127.0.0.1:8088, configure a model" width="100%" />
</p>

**Windows (PowerShell)**

```powershell
irm https://raw.githubusercontent.com/xkx121029/HappyClaw/main/scripts/install.ps1 | iex
happyclaw run
```

**macOS / Linux**

```bash
curl -fsSL https://raw.githubusercontent.com/xkx121029/HappyClaw/main/scripts/install.sh | bash
happyclaw run
```

Open **http://127.0.0.1:8088**. The first boot creates the local user automatically and lands on **Home**. There is one thing left to do: configure a model under **Models**. Once an expert can talk, the rest of the console opens up.

## ✨ What You Get

<p align="center">
  <img src="docs/assets/readme-features.svg" alt="HappyClaw capabilities: chat, experts, AgentTeams, connectors, knowledge base, plugins, ACP, terminal/browser/desktop, scheduled jobs" width="100%" />
</p>

- **A home that waits for you.** Home collects phone pairing requests, questions and approvals stuck mid-run, and finished or failed Bao tasks into one inbox. You approve, answer or acknowledge in place; handled rows stay put instead of disappearing. Unread state is tracked per item, so opening the page never marks everything as read. A half-ring activity core shows which conversations are running right now.
- **Bao, the dispatcher.** Bao is a page, not another chat: each request is routed to an expert (or a project), dispatched, followed up, and reported back with the decision, the reason and the result. `/bao` works across projects; `/bao?project=…` stays inside one project. Team members are never offered as direct dispatch targets.
- **Experts, teams and projects.** Every expert owns its workspace, model, skills, channels and cron jobs. **AgentTeams (Beta)** add a coordinator that schedules several experts for work needing more than one perspective — see [docs/expert-teams.md](docs/expert-teams.md). Projects bind conversations to their own directory instead of the expert's private one.
- **Quick chat.** A pinned first-level entry that starts a workspace-free conversation with your default expert — no files, no project, just the question.
- **SOLO workspace.** Three resizable panes — conversation rail, chat, editor — with a terminal, file tree, browser pane, plan panel and diff drawer for finishing a complete change without switching pages.
- **Workbench and control.** Terminal AI+ (a browser shell), Browser AI+ (Chromium automation, screenshots, remote browsing), cloud hosts, Remote Desktop for Linux, Windows and macOS, plus a direct device link to your phone (screenshot, tap, swipe) and phone pairing.
- **Channels and connectors.** Browser chat plus Feishu, DingTalk, QQ, WeChat, WeCom, Telegram and Discord on the IM side; Tencent Docs, Tencent Meeting, Notion, TickTick and the Feishu / WeCom CLIs through OAuth and MCP — see [docs/connectors.md](docs/connectors.md).
- **Knowledge, skills and plugins.** RAG over your own documents, reusable skill packages, per-expert skill/tool switches, MBTI personas and sub-agents, and a plugin market that keeps the HappyClaw catalog and the DSH source in separate lists.
- **Automation.** Natural-language or cron schedules that run inside the same process, ACP runners for outbound coding agents, and cloud bridge peers — all visible from the same console.

## 🖥️ Web Console

After `happyclaw run`, open **http://127.0.0.1:8088**:

| Page | What it does |
|------|--------------|
| **Home** | Inbox of pairing requests, open questions/approvals and Bao results; live activity ring; session quick menu |
| **Chat** | Talk to experts; attachments, tool calls, streaming replies, project-bound threads |
| **Quick chat** | Workspace-free conversation with the default expert |
| **Bao** | Route, dispatch and follow up work across experts and projects |
| **SOLO** | Full-change workspace: conversations, chat, editor, terminal, file tree, browser, plan and diff |
| **Experts** | Your experts, your teams and the expert market; models, workspaces and MBTI personas |
| **Automation** | Visual scheduled jobs, run-now and execution history |
| **Personalization** | Skills, sub-agents, tools, plugins, MBTI and memory for the active expert |
| **Channels** | IM platform setup and webhooks |
| **Models** | Chat, embedding, generation, voice, search and decision models |
| **Token usage** | Consumption overview, broken down by channel and session |
| **Phone sessions / control / info** | Session list for phones, paired devices, device status and Today data |
| **Connectors** | OAuth applications and MCP gateways |
| **Skill packages** | Install, mount and copy reusable skill packs |
| **Knowledge bases** | Document corpora and semantic retrieval |
| **Cloud bridge** | Remote bridge peers |
| **Workbench** | Terminal AI+, Browser AI+ and cloud hosts |
| **Remote desktop** | Server desktop, device direct link and phone pairing |
| **ACP** | Outbound coding-agent runners |
| **Storage** | Object storage and sandbox backends for experts |
| **Plugins** | Installed plugins, the HappyClaw catalog and the DSH source |
| **Security** | Tool guard rules and audit |
| **App settings** | Updates, environment variables and advanced options |

Bao and SOLO are also pinned above the grouped navigation. The sidebar itself is customizable: groups, order and visibility are stored per install.

### A look inside

<p align="center">
  <img src="docs/assets/use-02-chat.png" alt="Chat with an expert: streaming replies, tool calls and attachments" width="49%" />
  <img src="docs/assets/use-03-agent.png" alt="Experts: per-expert model, workspace, skills and cron" width="49%" />
</p>
<p align="center">
  <img src="docs/assets/use-05-cron.png" alt="Automation: visual scheduled jobs and run history" width="49%" />
  <img src="docs/assets/use-08-browser-ai.png" alt="Browser AI+: Chromium automation and screenshots" width="49%" />
</p>

<p align="center"><sub>Chat · Experts · Automation · Browser AI+ — screenshots may lag slightly behind the current build.</sub></p>

Interactive API docs are off by default; set `"enable_api_docs": true` in `config.json` to serve `/api/docs`.

## 🧠 Architecture

<p align="center">
  <img src="docs/assets/readme-architecture.svg" alt="One Python process: surfaces, FastAPI API, domain layer, happyclaw-harness and happyclaw-gateway, SQLite/PostgreSQL storage" width="100%" />
</p>

The whole stack is one process. `HappyClawServer.start()` wires the runtime tree in dependency order and attaches FastAPI/uvicorn; there is no worker, no external queue and no required service beyond the model provider you configure. Configuration, chat history, workspaces and credentials live in `~/.happyclaw/`.

<p align="center">
  <img src="docs/assets/readme-lifecycle.svg" alt="One turn, end to end: you → FastAPI → AgentManager → harness → model, then streaming tokens, tool calls and HITL approvals back" width="100%" />
</p>

### Fused backend (single final form)

Python and Rust are merged into one backend inside this repository: the Rust host (`rust-host/`, binary `hc`) owns HTTP/WS, auth, the SQLite control plane and process supervision; Python stays as the turn brain in sidecar form (`python -m happyclaw.infra.sidecar`, NDJSON v1: `request`/`response`/`chunk`/`cancel`, plus `--health`) and reuses this repository's `AgentManager`, so tools, memory, IM and browser behavior are identical.

- **Default entry**: `happyclaw-launcher` (`tools/happyclaw-launcher`) selects the backend from `HAPPYCLAW_HOST` — `rust` (default) starts `hc run --pipeline sidecar`; `python` starts the Python host. Under `HAPPYCLAW_HOST=python` the `hc` binary exits with code 3, and the launcher automatically falls back to the Python host (same home, zero data migration).
- **Development**: `make dev-backend` / `make dev` use the fused entry (building `hc` and the launcher on first run); `make run-fused` starts it alone, `make run-rust` remains the echo-pipeline smoke test.
- **Other pipeline**: `--pipeline native` runs fully in Rust (OpenAI-compatible / Anthropic streaming, tool loop, HITL) for browser chat turns; IM, knowledge retrieval, plugins and browser/desktop/PTY execution still run through the sidecar/Python.
- **Capability boundary**: capabilities implemented only in Python return an explicit `501 HOST_NOT_IMPLEMENTED` or a real empty state from the Rust host — never fabricated data.

Sidecar contract: `src/happyclaw/infra/sidecar/{protocol,runtime,app}.py`. Merge and verification records: `rust-host/docs/merge-plan.md`, `rust-host/docs/stage2-verification.md`, `rust-host/docs/stage3-verification.md`.

<details>
<summary><b>Repository layout</b></summary>

```text
src/happyclaw/
  config.py    environment configuration
  launch.py    HappyClawServer boot + uvicorn
  infra/       business core (agents, gateway/process, control, cron, db, plugins, dsh, …)
  api/         HTTP layer — FastAPI routers, WebSocket and SSE
  cli/         CLI layer — Click commands
  dashboard/   built React SPA (wheel artifact)

dashboard/     frontend source (React + Vite + TypeScript) — edit here, then make build-frontend
desktop/       Electron shell and portable packaging
docker/        Docker Compose, entrypoint, build scripts
docs/          usage and architecture documentation
scripts/       installers, release and packaging helpers
tests/         unit/ + integration/
vendor/        vendored happyclaw library wheels
```

</details>

Full detail: [docs/architecture.md](docs/architecture.md).

## 📦 Install

| Method | Platform | Command |
|--------|----------|---------|
| One-liner | macOS / Linux | `curl -fsSL https://raw.githubusercontent.com/xkx121029/HappyClaw/main/scripts/install.sh \| bash` |
| One-liner | Windows | `irm https://raw.githubusercontent.com/xkx121029/HappyClaw/main/scripts/install.ps1 \| iex` |
| Repo script | macOS / Linux | `bash scripts/install.sh` |
| Repo script | Windows | `powershell -ExecutionPolicy Bypass -File scripts/install.ps1` |
| PyPI | Any | `pip install happyclaw` |
| Docker | Any | `docker compose -f docker/docker-compose.yml up -d --build` |

Installers provision an isolated environment at `~/.happyclaw/venv` and a command wrapper at `~/.happyclaw/bin/happyclaw`; system Python is untouched. Open a new terminal afterwards so `happyclaw` is on your `PATH`.

Optional extras:

```bash
# Playwright Chromium for browser automation (skipped if system Chrome/Chromium exists)
bash scripts/install.sh --extras browser
```

Install flags (`--version`, `--from-source`; `--mirror` is Unix-only) are documented in [scripts/README.md](scripts/README.md).

### Standalone backend bundle

`make package-backend` builds the dashboard and then a PyInstaller **onedir** bundle at `dist/backend/happyclaw/`, which runs without Python on the target machine. Packaging always rebuilds the frontend first, because the SPA is embedded in the bundle — a frontend-only change still requires re-packaging.

### Docker

```bash
docker compose -f docker/docker-compose.yml up -d --build
# open http://localhost:8088
```

Single-user Docker needs no preset administrator password. The container initializes the database on first boot, binds the local owner automatically, and keeps data in `/data/.happyclaw`. See [docker/README.md](docker/README.md).

### Upgrade

```bash
happyclaw update          # replace the program; data under ~/.happyclaw/ is kept
happyclaw upgrade         # one-shot data migration: expert workspaces become projects
```

`happyclaw update` replaces the program only; the database, workspaces, secrets and `config.json` under `~/.happyclaw/` are preserved, and schema migrations run on the next boot. Back up first with `happyclaw backup create`.

## ⚙️ Configure Models

Models are configured per expert, or centrally under **Models** (chat, embedding, generation, voice, search and decision models).

```bash
happyclaw models              # provider presets and model resolution
happyclaw provider list       # configured providers
happyclaw provider --help     # add / edit / remove providers
```

Supported providers include OpenAI-compatible APIs, Anthropic, AWS Bedrock, DashScope (Qwen) and local Ollama. Add a provider with its Base URL and API key, select models, then run **Test connection** before saving. Ollama connects to the local daemon and needs no API key; loopback addresses bypass the system proxy automatically.

Common commands:

```bash
happyclaw agent list                 # experts
happyclaw agent create               # create an expert
happyclaw channel list               # IM channels
happyclaw skills list --agent main   # skills
happyclaw cron list                  # scheduled jobs
```

Environment variables and the full `config.json` schema: [docs/configuration.md](docs/configuration.md).

## 📁 Data Directory & Backups

```text
~/.happyclaw/                      ← install and data root
├── config.json                    # process settings (port, TLS, database, …)
├── env                            # optional environment variables (API keys, …)
├── happyclaw.db                   # SQLite control plane
├── agents/<agent_id>/             # per-expert workspace (SOUL.md, skills, files)
├── projects/<project_id>/         # project roots created from the console
├── sessions/<thread_id>/          # per-conversation roots for threads without a project
├── skill-packages/                # installed skill package content
├── knowledge/                     # knowledge base files
├── plugins/                       # plugins installed from the HappyClaw catalog
├── market/dsh/<plugin>/           # plugins installed from the DSH source
├── security/tool_guard/           # shell allow / deny rules
├── ssl/                           # TLS certificates and ACME account keys
├── secrets/                       # Tencent Cloud authorization cache (cloud/, cloud.key)
├── connector-cli/                 # isolated config dirs for connector CLIs
├── avatars/                       # uploaded portraits (experts, knowledge bases, …)
├── backups/                       # archives written by happyclaw backup create
├── logs/                          # runtime logs (daily rotation)
├── venv/                          # Python environment created by the installer
└── bin/happyclaw                  # command wrapper
```

Set `HAPPYCLAW_HOME` to move the whole data root to another disk.

### Backup and restore

```bash
happyclaw backup create              # archive DB + workspaces + config
happyclaw backup restore <archive>   # restore into ~/.happyclaw
happyclaw backup auto status         # automatic backup settings
happyclaw backup auto run            # run one automatic backup now
```

Automatic backups are **off by default** (`backup.auto_enabled`). Once enabled they run inside the `happyclaw run` process daily at 04:00 and keep 7 archives. Retention only prunes `happyclaw-auto-backup-*` archives; manual backups are never deleted.

> The CLI archive excludes chat history by default; add `--include-chats` for a full migration. Automatic backups and the tray "Back up now" action include chats (`backup.include_chats: true`). SQLite and PostgreSQL backups are not interchangeable — restore with the same database engine that produced the archive.

Step-by-step move / rollback commands: [docs/migration-and-restore.md](docs/migration-and-restore.md).

## 📖 CLI Reference

| Command | Description |
|---------|-------------|
| `happyclaw init` | Bootstrap `~/.happyclaw/` (database and runtime directories) |
| `happyclaw run` | Start the server in the foreground |
| `happyclaw service start` | Install and start as a system service (systemd / launchd) |
| `happyclaw agent` | Create, list, start and stop experts |
| `happyclaw channel` | Install and manage IM channels |
| `happyclaw chats` | Session list and interactive chat |
| `happyclaw acp` | stdio ACP server for IDEs |
| `happyclaw cron` | Manage scheduled jobs |
| `happyclaw models` / `happyclaw provider` | Provider presets, resolution and credentials |
| `happyclaw skills` | Enable or disable skills per expert |
| `happyclaw plugin` | Install and manage third-party plugins |
| `happyclaw backup` | Create and restore backups |
| `happyclaw migrate` | Import an OpenClaw or Hermes Agent setup into an expert |
| `happyclaw upgrade` | Turn expert workspaces into projects, keeping history |
| `happyclaw bridge` | Manage remote bridge peers |
| `happyclaw cloud` | Tencent Cloud credential bridge (`tccli` import) |
| `happyclaw memory` | Memory maintenance (backup and slim) |
| `happyclaw update` | Check for and install updates |
| `happyclaw selfcheck` | Import the agent stack and compile a throwaway graph |
| `happyclaw version` | Show the installed version |
| `happyclaw completion` | Shell completion utilities |
| `happyclaw config` | CLI defaults (pinned user / agent) |
| `happyclaw clean` | Clear CLI state or wipe `~/.happyclaw/` |

> `happyclaw user`, `happyclaw admin` and `happyclaw captcha` are inherited from the upstream engine and remain for compatibility only; they do not gate access in this single-user build.

Full reference: [docs/cli.md](docs/cli.md).

## 📱 Phone & Devices

Two different things, both from the same console:

- **Phone access** — **App settings → Phone access** switches the listener from `127.0.0.1` to a LAN address so a phone browser can open the same console, and generates an access token. Binding and token changes take effect after a restart; the page says so and offers a restart entry. This exposes the service to your LAN — make sure that is what you want.
- **Mobile UI** — phones get a mobile-first layout under `/m` with bottom tabs (Home, Quick chat, Chat, Bao, Experts, More), independent of the desktop grid. It can be added to the home screen as a standalone app. Opening the web UI on a phone never requires pairing.
- **Device link** — a phone app can pair with this machine using an address and a pairing code. Requests appear in **Home** and under **Remote desktop → Phone pairing**; approving lets the phone exchange messages with HappyClaw. After pairing, **Remote desktop → Device direct link** can screenshot, tap and swipe the device, and **Phone info** shows its status plus the Today snapshot (apps, notifications, calendar) with per-permission prompts.

## 🛠️ Development

**Prerequisites:** Python 3.12+, Node 18+, [uv](https://docs.astral.sh/uv/)

```bash
# Backend
make install
make all                   # format + lint + typecheck + test

# Frontend (separate terminal)
make dev-frontend          # Vite dev server on :5173
make build-frontend        # production build → src/happyclaw/dashboard/
```

Individual targets: `make test`, `make test-fast`, `make lint`, `make typecheck`, `make format`, `make lint-frontend`, `make typecheck-frontend`. Release checks: [docs/RELEASE-CHECKLIST.md](docs/RELEASE-CHECKLIST.md). The Electron desktop shell in `desktop/` is a separate pnpm package.

## 🔒 Security & Privacy

- **Local-first** — config, chats, workspaces and credentials live in `~/.happyclaw/`.
- **Local boundary** — binds to `127.0.0.1` by default; LAN exposure requires the explicit phone-access switch or `--host`.
- **Tool guardrails** — risky tools and shell commands follow the rules in `~/.happyclaw/security/tool_guard/`; approvals surface in Home before they run.
- **Device permissions** — notification, app-list and calendar access on a paired phone are opt-in, with allow / deny lists.
- **No vendor lock-in** — swap model providers, storage backends and channels.

## 🧬 Upstream notes

HappyClaw is a productized build on top of an upstream open-source engine, not a rewrite. The agent runtime, gateway, API and plugin/skill system are the upstream engine; this repository changes the product around it.

| | Upstream | This repository |
|---|---|---|
| Positioning | Self-hosted assistant for multiple users / teams | Single local user, one process, one machine |
| Accounts | Register, login, invitations, roles, JWT | No login surface; the local owner is created at first boot |
| Branding | Upstream brand | HappyClaw (installers, dashboard, docs) |
| Engine contract | Upstream command, data root, env vars, `/api` | HappyClaw naming, old data auto-converted |
| License | MIT | MIT |

**What changed in this build**

- Documentation rewritten around "start it and work": no login, team, permission or multi-tenant setup chapters.
- Installers, Docker metadata, the dashboard and the CLI help text now present the product as HappyClaw.
- Legacy account tables, `/api/auth/*` endpoints and metadata flags remain in the schema but no longer participate in access control.
- Upstream team-era docs and some internal module names may still mention HappyClaw; where they do, treat them as historical context.

**What stays the same**

- `happyclaw` CLI, `~/.happyclaw/` data root, `HAPPYCLAW_*` environment variables and the PyPI package name.
- Agent runtime (`happyclaw-harness`), IM gateway (`happyclaw-gateway`), REST/WS API, connectors, ACP, knowledge base, plugins and scheduling.
- Data and backup formats, so an upstream installation can be upgraded in place.

The change log for the single-user pass is in [CHANGELOG.md](CHANGELOG.md).

## ❓ FAQ

**The page at http://127.0.0.1:8088 does not open.**
Make sure `happyclaw run` is still running without errors, and use the actual port if you changed it. First boot also creates the data directory, so give it a few seconds.

**Do I need to log in?**
No. There is no login page and no account system; the console opens as the local user.

**What is the difference between Chat, Quick chat, Bao and SOLO?**
Chat is a conversation bound to an expert and usually a workspace. Quick chat is the same expert without a workspace. Bao does not answer by itself: it routes the request to an expert or project, dispatches it and reports back. SOLO is the three-pane workspace for completing a code or file change end to end.

**How do I open the console on my phone?**
Turn on **App settings → Phone access**, restart, then open the shown LAN URL (or install the mobile app and pair with the code). Pairing is only needed for the device-link channel — plain browser access on the same network does not require it.

**Model test connection fails.**
Check the API key, base URL, network access and account quota. For local models, confirm Ollama is running.

**Where is my data, and how do I move it?**
Everything is under `~/.happyclaw/`. Run `happyclaw backup create --include-chats -o <path>`, copy the archive to the new machine, then `happyclaw backup restore <archive> --yes`. Full steps and rollback: [docs/migration-and-restore.md](docs/migration-and-restore.md).

**Port already in use?**
Start on another port with `happyclaw run --port 8090`, or edit `port` in `~/.happyclaw/config.json`.

More troubleshooting: [docs/user-guide.md](docs/user-guide.md).

## 🤝 Contributing

1. Fork the repository
2. Create a feature branch (`git checkout -b feature/amazing-feature`)
3. Run `make all` before submitting
4. Open a pull request

See [CONTRIBUTING.md](CONTRIBUTING.md). Security issues: [SECURITY.md](SECURITY.md). Module boundaries: [AGENTS.md](AGENTS.md).

## 📋 Changelog

See [CHANGELOG.md](CHANGELOG.md).

## 📄 License & Acknowledgements

MIT — see [LICENSE](LICENSE).

HappyClaw is derived from an upstream open-source project (MIT), and builds on its `happyclaw-harness` (LangGraph chat runtime) and `happyclaw-gateway` (IM channel pipeline) libraries. Thanks to the upstream maintainers and to the FastAPI, React and Ant Design projects this workbench is assembled from.

**Character artwork —** special thanks to [@blessonism](https://github.com/blessonism) and the [grok-icon-study](https://github.com/blessonism/grok-icon-study) project, which provided the character design that gives HappyClaw its face.

---

<p align="center">
  <img src="docs/assets/happyclaw-logo.svg" alt="HappyClaw" width="220" />
</p>
<p align="center"><sub>HappyClaw · MIT · <a href="#-quick-start">Back to top ↑</a> · <a href="README_CN.md">中文</a></sub></p>
