#!/usr/bin/env python3
"""Shared verification gate for autonomous coding agents (OpenHands, Orca, CI).

Both Orca-orchestrated CLI agents and OpenHands converge on this single contract:
a deterministic, machine-readable command set that reflects the project's real
ship bar (Makefile + AGENTS.md §6). Agents self-loop on the exit code / JSON
summary instead of guessing which checks to run.

Usage:
    python tools/agentic/agent_gate.py all            # full stack ship bar
    python tools/agentic/agent_gate.py backend        # ruff + mypy + pytest
    python tools/agentic/agent_gate.py frontend       # tsc + eslint + prettier + vitest
    python tools/agentic/agent_gate.py i18n           # zh/en locale parity
    python tools/agentic/agent_gate.py quick          # fast feedback (no full pytest)
    python tools/agentic/agent_gate.py all --json     # structured result for agents

Exit codes:
    0  all selected checks passed
    1  one or more checks failed
    2  invalid arguments / missing toolchain
"""

from __future__ import annotations

import argparse
import json
import shutil
import subprocess
import sys
import time
from dataclasses import asdict, dataclass
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
DASHBOARD = REPO_ROOT / "dashboard"


@dataclass
class Check:
    name: str
    scope: str
    cmd: list[str]
    cwd: Path
    fast: bool = True  # included in `quick` (fast feedback tier)


def _uv() -> str:
    return "uv" if shutil.which("uv") else ""


def _run_prefix() -> list[str]:
    return ["uv", "run"] if _uv() else []


def build_checks() -> list[Check]:
    p = _run_prefix()
    return [
        Check("ruff-check", "backend", [*p, "ruff", "check", "src", "tests"], REPO_ROOT),
        Check(
            "ruff-format", "backend",
            [*p, "ruff", "format", "--check", "src", "tests"], REPO_ROOT,
        ),
        Check("mypy", "backend", [*p, "mypy", "src/happyclaw"], REPO_ROOT),
        Check(
            "pytest", "backend",
            [*p, "pytest", "-n", "auto", "-m", "not live"], REPO_ROOT, fast=False,
        ),
        Check("pytest-fast", "backend", [*p, "pytest", "-n", "auto", "-m", "not live and not slow"], REPO_ROOT),
        # New dashboard tsconfig lives at dashboard/next/tsconfig.json (no root tsconfig).
        Check("tsc", "frontend", ["npx", "tsc", "-p", "next/tsconfig.json", "--noEmit"], DASHBOARD),
        Check("eslint", "frontend", ["npm", "run", "lint"], DASHBOARD, fast=False),
        Check("prettier", "frontend", ["npm", "run", "format:check"], DASHBOARD, fast=False),
        Check("vitest", "frontend", ["npm", "run", "test"], DASHBOARD),
        Check(
            "locale-parity", "i18n",
            ["npx", "vitest", "run", "--config", "vitest.next.config.ts",
             "next/src/i18n/localeParity.test.ts", "next/src/i18n/locale.test.ts"],
            DASHBOARD,
        ),
    ]


SELECTION: dict[str, list[str]] = {
    "all": ["backend", "frontend", "i18n"],
    "backend": ["backend"],
    "frontend": ["frontend"],
    "i18n": ["i18n"],
    "quick": ["backend", "frontend", "i18n"],
}


def select_checks(target: str, only_fast: bool) -> list[Check]:
    checks = build_checks()
    scopes = SELECTION[target]
    quick = only_fast or target == "quick"
    chosen: list[Check] = []
    for c in checks:
        if c.scope not in scopes:
            continue
        # Full pytest / eslint / prettier are slow; skip in quick tier.
        if c.name == "pytest-fast" and not quick:
            continue
        if quick and not c.fast:
            continue
        chosen.append(c)
    return chosen


def _resolve_cmd(cmd: list[str]) -> list[str]:
    """On Windows, npm/npx/uv resolve to .cmd/.exe shims; subprocess needs the
    full path when shell=False. Resolve the executable once, cross-platform."""
    if not cmd:
        return cmd
    exe = shutil.which(cmd[0])
    return [exe or cmd[0], *cmd[1:]]


def run_check(c: Check) -> dict:
    started = time.monotonic()
    try:
        proc = subprocess.run(
            _resolve_cmd(c.cmd), cwd=str(c.cwd), capture_output=True, text=True,
            errors="replace", check=False,
        )
        ok = proc.returncode == 0
        output = (proc.stdout + "\n" + proc.stderr).strip()
        return {
            "name": c.name,
            "scope": c.scope,
            "command": " ".join(c.cmd),
            "ok": ok,
            "returncode": proc.returncode,
            "duration_s": round(time.monotonic() - started, 2),
            "tail": "\n".join(output.splitlines()[-25:]) if not ok else "",
        }
    except OSError as exc:
        return {
            "name": c.name,
            "scope": c.scope,
            "command": " ".join(c.cmd),
            "ok": False,
            "returncode": 127,
            "duration_s": round(time.monotonic() - started, 2),
            "tail": f"failed to launch: {exc}",
        }


def main() -> int:
    parser = argparse.ArgumentParser(description="HappyClaw agent verification gate")
    parser.add_argument(
        "target", nargs="?", default="all",
        choices=sorted(SELECTION), help="scope to verify (default: all)",
    )
    parser.add_argument("--fast", action="store_true", help="skip full pytest")
    parser.add_argument("--json", action="store_true", help="emit JSON result")
    parser.add_argument("--only", help="comma-separated check names to run")
    args = parser.parse_args()

    checks = select_checks(args.target, args.fast)
    if args.only:
        wanted = {s.strip() for s in args.only.split(",") if s.strip()}
        checks = [c for c in checks if c.name in wanted]
        if not checks:
            print(f"No checks matched --only={args.only}", file=sys.stderr)
            return 2

    results = []
    for c in checks:
        if not args.json:
            print(f"[gate] {c.name:<14} ({c.scope}) ...", flush=True)
        results.append(run_check(c))

    failed = [r for r in results if not r["ok"]]
    summary = {
        "target": args.target,
        "repo": str(REPO_ROOT),
        "total": len(results),
        "passed": len(results) - len(failed),
        "failed": len(failed),
        "ok": not failed,
        "results": results,
    }

    if args.json:
        print(json.dumps(summary, ensure_ascii=False, indent=2))
    else:
        for r in results:
            status = "PASS" if r["ok"] else "FAIL"
            print(f"[gate] {status} {r['name']:<14} {r['duration_s']:>6.2f}s")
        for r in failed:
            print(f"\n--- {r['name']} failed ({r['command']}) ---")
            print(r["tail"])
        print(
            f"\n[gate] {summary['passed']}/{summary['total']} passed"
            + (" - GREEN" if summary["ok"] else " - RED")
        )
    return 0 if summary["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
