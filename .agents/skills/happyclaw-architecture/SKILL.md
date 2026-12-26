---
name: happyclaw-architecture
description: This skill should be used when editing backend Python code, API routes, agent workspaces, or dashboard frontend in HappyClaw. Provides the module boundaries and key patterns that keep changes consistent with the codebase.
paths:
- "src/happyclaw/**/*.py"
- "dashboard/next/src/**/*.{ts,tsx}"
---

# HappyClaw Architecture Guardrails

Full source of truth: `AGENTS.md` (read §5 Module boundaries, §7 Key patterns, §8 Do not).

## Layer boundaries

- Routers receive `server: HappyClawServer = Depends(get_server)`; core services live on `server.services` (`SharedServices`, `infra/db/services.py`).
- **Never** import repos at module level outside `SharedServices` / `RepoBundle`.
- Use DI; do not construct service dependency chains inside route handlers.

## Agent workspace I/O (critical)

- All reads/writes of agent workspace **content files** go through `HarnessAgent.workspace` (`BackendWorkspace`).
- **Do not** use `agent.backend` directly, `resolve_harness_backend`, or `Path.write_text` / `read_text` on `~/.happyclaw/agents/<id>/`.
- **Do not** branch on backend type or `virtual_mode` in HappyClaw; path rules belong in `BackendWorkspace`.
- Pass workspace-relative paths; `"/"` is distinct from `"."` inside `BackendWorkspace`.
- Dashboard leading-`/` paths are normalized by `workspace_api_path()` before the call.

## Agent scope & ownership

- Most routes use `/api/agents/{agent_id}/…`; a few legacy ones use `X-HappyClaw-Agent-Id`.
- Always load the agent row then `_assert_agent_owner(row, user)` (or admin bypass).

## Frontend (`dashboard/next/src/`)

- Dashboard source is `dashboard/`, build output is `src/happyclaw/dashboard/` (run `make build-frontend` after UI changes).
- Keep zh/en i18n keys in parity; run `python tools/agentic/agent_gate.py i18n`.

## Cross-platform

- CI runs on Linux **and** Windows; write cross-platform tests (no Unix-only paths/shell assumptions).

## Verification

Run `python tools/agentic/agent_gate.py quick` before declaring done.
