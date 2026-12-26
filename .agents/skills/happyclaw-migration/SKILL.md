---
name: happyclaw-migration
description: This skill should be used when working on Octop-to-HappyClaw migration, the /admin/migrate page, SetupPage migrate step, or octop_transfer.py. Provides the invariants of the migration pipeline.
triggers:
- octop migration
- 从 Octop 迁移
- migrate page
- octop_transfer
paths:
- "src/happyclaw/infra/migration/**"
- "src/happyclaw/api/routers/octop_migration.py"
- "dashboard/next/src/pages/admin/MigratePage.tsx"
- "dashboard/next/src/pages/SetupPage.tsx"
---

# Octop Migration Invariants

Core files:
- `src/happyclaw/infra/migration/octop_transfer.py` — source discovery (local dirs + Docker), staging DB upgrade, path rewrite `.octop`→`.happyclaw`, target backup, attachment/workspace copy, ATTACH row import, integrity check.
- `src/happyclaw/api/routers/octop_migration.py` — `GET /api/migration/octop/sources`, `GET .../sources/{id}`, `POST .../jobs`, `GET .../jobs/{id}`.
- Frontend: `dashboard/next/src/api/migration.ts`, `pages/admin/MigratePage.tsx`, `pages/SetupPage.tsx` (migrate step), i18n `migration` block in `zh.ts`/`en.ts`.

## Invariants

1. **Never mutate the source** — all reads are read-only; write to staging first, then atomic swap after backup.
2. **Always back up the target** before import, and expose the rollback/backup path to the UI.
3. **Path rewrite** `.octop` → `.happyclaw` must be applied consistently to DB rows and file paths.
4. **Integrity check** after import; report per-stage progress and failures to the job polling endpoint.
5. **Refresh runtime services** after a successful migration so the backend sees new agents/sessions.

## Verification

```bash
python tools/agentic/agent_gate.py backend --only pytest-fast,ruff-check
python tools/agentic/agent_gate.py i18n
```
