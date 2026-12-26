#!/usr/bin/env python3
"""Unified launcher for the integrated upstream tools.

    python tools/agentic/run.py openhands [--task "..."]
    python tools/agentic/run.py orca

- `openhands`: launches the isolated OpenHands CLI (installed by bootstrap.py)
  in this repo, with the shared verification gate injected as the acceptance
  contract so the autonomous loop converges on the real ship bar.
- `orca`: prints ready-to-open worktrees and the Orca workflow steps.

Does not launch interactive/TUI processes from automation; prints the exact
command for a human or an interactive terminal to execute.
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bootstrap  # noqa: E402

REPO_ROOT = Path(__file__).resolve().parents[2]
GATE = "python tools/agentic/agent_gate.py quick"


def cmd_openhands(args: argparse.Namespace) -> int:
    entry = bootstrap.openhands_entry()
    if not entry:
        print("[run] OpenHands CLI not installed. Run first:", file=sys.stderr)
        print("  python tools/agentic/bootstrap.py install-openhands", file=sys.stderr)
        return 1
    print("[run] Acceptance contract for this repo:")
    print(f"  {GATE}")
    print("[run] Launch OpenHands CLI in an interactive terminal:")
    print(f"  cd {REPO_ROOT}")
    print(f"  {entry}")
    if args.task:
        print(f"\n[run] Suggested first task: {args.task}")
        print(f"  Verify with: {GATE}")
    return 0


def cmd_orca(_args: argparse.Namespace) -> int:
    print("[run] Orca is a desktop IDE — open this folder in Orca, then:")
    print("  1. python tools/agentic/orchestrate.py create <name>")
    print("  2. Add each .worktrees/<name> as an Orca workspace")
    print(f"  3. Run in each workspace: {GATE}")
    print("  4. Compare diffs side by side and merge the winner")
    return 0


def main() -> int:
    p = argparse.ArgumentParser(description="Launch integrated upstream tools")
    sub = p.add_subparsers(dest="command", required=True)
    po = sub.add_parser("openhands")
    po.add_argument("--task", help="optional task description to display")
    sub.add_parser("orca")
    args = p.parse_args()
    return {"openhands": cmd_openhands, "orca": cmd_orca}[args.command](args)


if __name__ == "__main__":
    raise SystemExit(main())
