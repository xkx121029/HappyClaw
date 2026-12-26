#!/usr/bin/env python3
"""Git-worktree orchestration helper for parallel coding agents (Orca / Capy).

Orca isolates each parallel agent in its own git worktree so multiple CLI
agents (Claude Code, Codex, OpenCode, ...) can edit the same repo without
clobbering each other. This helper makes that workflow repeatable and safe:

    python tools/agentic/orchestrate.py list
    python tools/agentic/orchestrate.py create <name> [--base refactor/backend-rewrite]
    python tools/agentic/orchestrate.py status <name>
    python tools/agentic/orchestrate.py remove <name> [--force]

Safety:
    - Names must be slug-safe (no path traversal).
    - Worktrees live under `.worktrees/` (already gitignored), never over the
      main checkout; existing worktrees are never overwritten.
    - `remove` refuses a dirty worktree unless --force is given.
    - Never touches `dashboard/NUL` (Windows reserved name) or `.venv/`.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
WORKTREE_ROOT = REPO_ROOT / ".worktrees"
SLUG = re.compile(r"^[a-zA-Z0-9][a-zA-Z0-9._-]*$")


def git(*args: str, cwd: Path = REPO_ROOT) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["git", *args], cwd=str(cwd), capture_output=True, text=True, errors="replace",
    )


def wt_path(name: str) -> Path:
    return WORKTREE_ROOT / name


def cmd_list(_args: argparse.Namespace) -> int:
    proc = git("worktree", "list", "--porcelain")
    if proc.returncode != 0:
        print(proc.stderr, file=sys.stderr)
        return proc.returncode
    entries: list[dict[str, str]] = []
    cur: dict[str, str] = {}
    for line in proc.stdout.splitlines():
        if not line.strip():
            if cur:
                entries.append(cur)
                cur = {}
        elif line.startswith("worktree "):
            cur["path"] = line[len("worktree "):]
        elif line.startswith("HEAD "):
            cur["head"] = line[len("HEAD "):][:12]
        elif line.startswith("branch "):
            cur["branch"] = line[len("branch "):].removeprefix("refs/heads/")
        elif line == "detached":
            cur["branch"] = "(detached)"
    if cur:
        entries.append(cur)
    print(json.dumps(entries, ensure_ascii=False, indent=2))
    return 0


def cmd_create(args: argparse.Namespace) -> int:
    if not SLUG.match(args.name):
        print(f"Invalid worktree name: {args.name!r}", file=sys.stderr)
        return 2
    target = wt_path(args.name)
    if target.exists():
        print(f"Worktree already exists: {target}", file=sys.stderr)
        return 1
    base = args.base or "HEAD"
    branch = f"agent/{args.name}"
    WORKTREE_ROOT.mkdir(parents=True, exist_ok=True)
    proc = git("worktree", "add", "-b", branch, str(target), base)
    if proc.returncode != 0:
        print(proc.stderr, file=sys.stderr)
        return proc.returncode
    print(f"Created worktree {target} on branch {branch} (base {base})")
    print(f"Gate: python {target.as_posix()}/tools/agentic/agent_gate.py quick")
    return 0


def cmd_status(args: argparse.Namespace) -> int:
    target = wt_path(args.name)
    if not target.is_dir():
        print(f"No such worktree: {target}", file=sys.stderr)
        return 1
    proc = git("status", "--porcelain", cwd=target)
    print(f"worktree: {target}")
    print(proc.stdout.strip() or "(clean)")
    return 0


def cmd_remove(args: argparse.Namespace) -> int:
    if not SLUG.match(args.name):
        print(f"Invalid worktree name: {args.name!r}", file=sys.stderr)
        return 2
    target = wt_path(args.name)
    if not target.is_dir():
        print(f"No such worktree: {target}", file=sys.stderr)
        return 1
    status = git("status", "--porcelain", cwd=target)
    if status.stdout.strip() and not args.force:
        print("Worktree has uncommitted changes; pass --force to remove anyway.", file=sys.stderr)
        return 1
    proc = git("worktree", "remove", "--force", str(target)) if args.force else git("worktree", "remove", str(target))
    if proc.returncode != 0:
        print(proc.stderr, file=sys.stderr)
        return proc.returncode
    print(f"Removed worktree {target}")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description="HappyClaw parallel-agent worktree helper")
    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("list", help="list worktrees as JSON")

    p_create = sub.add_parser("create", help="create an isolated worktree + branch")
    p_create.add_argument("name")
    p_create.add_argument("--base", help="base ref (default: HEAD)")

    p_status = sub.add_parser("status", help="show worktree git status")
    p_status.add_argument("name")

    p_remove = sub.add_parser("remove", help="remove a worktree")
    p_remove.add_argument("name")
    p_remove.add_argument("--force", action="store_true")

    args = parser.parse_args()
    return {"list": cmd_list, "create": cmd_create, "status": cmd_status, "remove": cmd_remove}[args.command](args)


if __name__ == "__main__":
    raise SystemExit(main())
