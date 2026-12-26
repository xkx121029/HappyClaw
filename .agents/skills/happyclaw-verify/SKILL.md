---
name: happyclaw-verify
description: This skill should be used when verifying changes, running tests, lint, typecheck, or before committing in the HappyClaw repo. Provides the single shared verification gate used by OpenHands, Orca-orchestrated agents, and CI.
triggers:
- verify
- run tests
- lint
- typecheck
- check before commit
- 验收
- 测试
---

# HappyClaw Verification Gate

Always verify through `tools/agentic/agent_gate.py` — the single contract shared by
OpenHands, Orca parallel agents, and CI. Do not invent ad-hoc check commands.

## Commands (run from repo root)

```bash
python tools/agentic/agent_gate.py all          # full stack ship bar
python tools/agentic/agent_gate.py quick        # fast feedback (pytest-fast)
python tools/agentic/agent_gate.py backend      # ruff + mypy + pytest
python tools/agentic/agent_gate.py frontend     # tsc + eslint + prettier + vitest
python tools/agentic/agent_gate.py i18n         # zh/en locale parity
python tools/agentic/agent_gate.py all --json   # machine-readable result
```

Target a single check when iterating: `--only ruff-check,ruff-format`, `--only tsc`, etc.

## What the gate enforces (AGENTS.md §6 / Makefile)

- Backend: `ruff check src tests`, `ruff format --check src tests`, `mypy src/happyclaw`, `pytest -n auto -m "not live"`
- Frontend (`dashboard/`): `npx tsc -b`, `npm run lint`, `npm run format:check`, `npm run test`
- i18n: `localeParity.test.ts` + `locale.test.ts`

## Rules

1. Fix the root cause; never relax lints/type checks or skip hooks to make the gate green.
2. After any `dashboard/` change, frontend checks must pass; after i18n key changes, run `i18n`.
3. `dashboard/NUL` is a Windows reserved-name artifact — ignore it, never commit it.
4. Full `make all` (with `format-all` write) still runs in git pre-commit and CI; the gate is the agent-facing read-only verification layer.
