---
name: happyclaw-frontend-parity
description: This skill should be used when working on frontend API parity, closing gaps from the API contract diff list, or updating the new dashboard against backend endpoints. Provides the parity tracking sources and closing procedure.
triggers:
- api parity
- frontend gap
- 契约差异
- 补齐端点
paths:
- "dashboard/next/src/api/**"
- "dashboard/next/src/pages/**"
---

# Frontend API Parity

Tracking sources (workspace root `E:/HAPPYclaw/docs/`):
- `frontend-api-gap-2026-12-21.md` — old → new API contract diff, grouped by path prefix.
- `frontend-parity-2026-12-21.md` — parity board, verified records, known residuals.

## Closing a gap

1. Confirm the backend endpoint exists in `src/happyclaw/api/routers/` and its schema in `openapi_meta.py`.
2. Add/update the typed client in `dashboard/next/src/api/`; keep types aligned with `types.ts`.
3. Wire the page component and add/adjust tests under `dashboard/next/src/`.
4. Update `zh.ts` and `en.ts` together; run `python tools/agentic/agent_gate.py i18n`.
5. Run `python tools/agentic/agent_gate.py frontend`.

## Low-coupling parallelization

Groups like `/admin`, `/agents`, `/auth`, `/knowledge-bases` are independent — run each in its own
worktree via `python tools/agentic/orchestrate.py create <group>` (Orca), then verify and review
diffs before merging. See `tools/agentic/tasks.json` for the task board.
