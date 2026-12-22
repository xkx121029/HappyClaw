# HappyClaw Console (next)

A ground-up rebuild of the HappyClaw dashboard. It talks to the same FastAPI
backend as the legacy dashboard, but ships its own design system, shell and page
set. **It is now the default frontend**: `make build-frontend` builds this app
into `src/happyclaw/dashboard`, which is what the backend serves.

The legacy antd console has been **removed** (2026-12-21) after reaching feature
parity. `next/` is the single console; `make build-frontend` produces it via
`npm run build`. The legacy tree is archived at
`docs/archive/dashboard-legacy-2026-12-21.tar.gz` and in git history.
See `docs/frontend-parity-2026-12-21.md` for the migration record (including
explicitly deferred features) and `docs/frontend-merge-plan-2026-12-21.md`
for the execution log.

## Run

```bash
cd dashboard
npm install
npm run dev:next        # http://localhost:5174, proxies /api → 127.0.0.1:8088
```

The backend must be running (`python -m happyclaw run`). The dev server proxies
`/api` and `/ws` to `http://127.0.0.1:8088`, so no CORS setup is needed.

## Build

```bash
npm run build:next       # typecheck + build → dashboard/next-dist
npm run build:next:prod  # typecheck + build → src/happyclaw/dashboard (served)
```

`build:next:prod` also emits `sw.js` (service worker) so the console stays
installable and can boot offline.

## Test

```bash
npm run test:next        # vitest, config: vitest.next.config.ts
```

Covers API envelope normalisation, the external store, theme persistence,
formatting helpers and the nav/route matcher.

## Routes

Paths mirror the legacy console so bookmarks, deep links and the mobile app keep
working. Tabs live in the URL (`/workbench/terminal`, `/admin/security?tab=audit`).

| Area | Paths |
| --- | --- |
| Main | `/home`, `/chat`, `/chat/:agentId/:threadId`, `/experts`, `/experts/:agentId`, `/tasks` |
| Personalization | `/personalization/{skills,subagents,tools,plugins,mbti,bao,memory,channels}` |
| Models | `/admin/models?tab={providers,voice,search,media,embedding}` |
| Usage | `/token-usage` |
| Mobile | `/mobile/{sessions,control,info}` |
| Resources | `/connectors`, `/skill-packages`, `/knowledge-bases`, `/bridge` |
| Control | `/workbench/{terminal,browser,cloud,devices}`, `/remote-desktop/{desktop,link,pair}`, `/acp` |
| Admin | `/admin/backend`, `/admin/plugins`, `/admin/security`, `/admin/advanced` |
| Other | `/agent-config`, `/solo`, `/bao`, `/setup`, `/plugins/:pluginId/:pageId` |

Legacy aliases (`/models`, `/usage`, `/skills`, `/knowledge`, `/channels`,
`/admin`, `/terminal`, `/remote-phone`, `/subagents`, `/mbti`, `/memory`,
`/workspace`, `/sessions`, `/cron-jobs`, `/advanced-settings`, `/environments`,
`/updates`, `/plugins`, `/orca/*`, `/happyclaw/*`) redirect to their new homes.

## Layout

```
next/
  index.html
  tsconfig.json
  src/
    api/          typed endpoint modules (one file per domain) + client.ts
    app/          shell: sidebar, top bar, mobile tabs, command palette, routes, prefetch
    components/   shared page-level building blocks
    design/       tokens.css, base.css, ui.css, shell.css
    hooks/        usePathTabs (URL-backed tabs)
    i18n/         zh/en dictionaries (i18next)
    lib/          formatting, timezone, class names, service worker
    pages/        one folder per area
    stores/       external stores (agents, theme, ui)
    ui/           primitives: Button, Field, Overlay, Data, Toast
```

## Coverage notes

Implemented end to end: chat (streaming, HITL approvals, attachments, history),
experts CRUD + runtime config, tasks, personalization (skills, subagents, tools,
plugin tools, MBTI, Bao, memory, channels), models (providers, voice, search,
media generation, embedding/ONNX), token usage, mobile (sessions, pairing,
access), connectors, skill packages, knowledge bases, bridge, workbench
(terminal, browser sessions, cloud hosts, device link), remote desktop, ACP,
admin (backups, plugins, security policy/rules/audit, env vars, updates, HTTPS,
observability, evolution, cognition), plugin pages, PWA.

Implemented (formerly legacy-only, now in `next`): plugin **surfaces** (10 slots)
and tool renderers with blob-ESM loading; bundled + DSH plugin markets; rich
document preview (PDF / DOCX / XLSX / images, lazy-loaded); Markdown code
highlighting, KaTeX and sandboxed Mermaid; chat message queue, search and
scroll-to-bottom; slash commands and text assist; appearance panel with motion
preference.

Explicitly deferred (see `docs/frontend-parity-2026-12-21.md`): teams / invites /
SSO / user-group management (single-user mode; team agents show in ExpertsPage);
trajectory drawer, dock panels, skill/expert/knowledge pickers, @mention and voice
input; workspace drawer / online editing; GlassLens, sidebar customization and
mascot. These are documented decisions, not unmigrated gaps.
