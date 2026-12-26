#!/usr/bin/env python3
"""Bootstrap the isolated upstream runtimes (OpenHands CLI / Orca desktop).

Design (see tools/agentic/upstream/manifest.json):
    - Upstream runtimes are installed into `.tools/` (gitignored), never vendored
      as multi-GB source into the main git repo. This keeps clone/CI fast and
      avoids Python version conflicts (OpenHands CLI pins Python 3.12, main
      venv is 3.13).
    - This script is the reproducible contract: anyone can recreate the exact
      runtimes from the pinned manifest with one command.

Usage:
    python tools/agentic/bootstrap.py status
    python tools/agentic/bootstrap.py install-openhands
    python tools/agentic/bootstrap.py check-orca
    python tools/agentic/bootstrap.py all
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
MANIFEST = Path(__file__).resolve().parent / "upstream" / "manifest.json"
DEFAULT_INDEX = "https://pypi.tuna.tsinghua.edu.cn/simple"


def _load() -> dict:
    return json.loads(MANIFEST.read_text(encoding="utf-8"))


def _run(cmd: list[str], cwd: Path = REPO_ROOT) -> int:
    exe = shutil.which(cmd[0])
    if exe:
        cmd = [exe, *cmd[1:]]
    print("[bootstrap] $", " ".join(cmd), flush=True)
    return subprocess.run(cmd, cwd=str(cwd), check=False).returncode


def venv_python(venv: Path) -> Path:
    return venv / "Scripts" / "python.exe" if (venv / "Scripts").is_dir() else venv / "bin" / "python"


def openhands_venv() -> Path:
    return REPO_ROOT / _load()["openhands"]["venv"]


def openhands_entry() -> Path | None:
    venv = openhands_venv()
    scripts = venv / "Scripts" if (venv / "Scripts").is_dir() else venv / "bin"
    name = _load()["openhands"]["entry"]
    for candidate in (f"{name}.exe", name, f"{name}.cmd"):
        p = scripts / candidate
        if p.is_file():
            return p
    return None


def openhands_runs() -> bool:
    entry = openhands_entry()
    if not entry:
        return False
    try:
        proc = subprocess.run(
            [str(entry), "--help"], capture_output=True, text=True,
            errors="replace", check=False, timeout=30,
        )
        return proc.returncode == 0
    except (OSError, subprocess.TimeoutExpired):
        return False


def status(_args: argparse.Namespace) -> int:
    m = _load()
    entry = openhands_entry()
    if not entry:
        print(f"OpenHands ({m['openhands']['pin']}): NOT installed")
    elif openhands_runs():
        print(f"OpenHands ({m['openhands']['pin']}): installed and runnable at {entry}")
    else:
        print(f"OpenHands ({m['openhands']['pin']}): installed at {entry} but NOT runnable"
              " (on native Windows this is usually pywin32/WSL — see docs/agentic-workflow.md)")
    orca = shutil.which("orca") or shutil.which("Orca")
    print("Orca desktop: " + (f"found on PATH ({orca})" if orca else "not on PATH (desktop app)"))
    print(f"Worktree helper: {REPO_ROOT / 'tools/agentic/orchestrate.py'}")
    print(f"Manifest: {MANIFEST}")
    return 0


def install_openhands(args: argparse.Namespace) -> int:
    m = _load()["openhands"]
    index = args.index or os.environ.get("UV_INDEX_URL") or DEFAULT_INDEX
    venv = openhands_venv()
    if not shutil.which("uv"):
        print("[bootstrap] uv is required (https://docs.astral.sh/uv/)", file=sys.stderr)
        return 2
    if sys.platform == "win32":
        print("[bootstrap] NOTE: OpenHands officially supports Windows via WSL only.")
        print("[bootstrap] Native Windows may fail on pywin32 DLLs; WSL is recommended.")

    if not venv.is_dir():
        rc = _run(["uv", "venv", "--python", m["python"], str(venv)])
        if rc != 0:
            return rc
    py = venv_python(venv)
    rc = _run(["uv", "pip", "install", "--index-url", index, "--python", str(py), m["pin"]])
    if rc != 0:
        return rc
    # openhands-sdk 1.21 omits authlib from its declared dependencies.
    rc = _run(["uv", "pip", "install", "--index-url", index, "--python", str(py), "authlib"])
    if rc != 0:
        return rc
    entry = openhands_entry()
    print(f"[bootstrap] OpenHands CLI installed: {entry}")
    if entry and not openhands_runs():
        print("[bootstrap] WARNING: CLI present but not runnable here; use WSL on Windows.",
              file=sys.stderr)
    return 0


def check_orca(_args: argparse.Namespace) -> int:
    m = _load()["orca"]
    print("[bootstrap] Orca is a desktop IDE (not a library). Install from:")
    print(f"  {m['upstream']}")
    print(f"  release check: {m['release_api']}")
    print("[bootstrap] Then point Orca at a worktree created by:")
    print("  python tools/agentic/orchestrate.py create <name>")
    return 0


def main() -> int:
    p = argparse.ArgumentParser(description="Bootstrap upstream agent runtimes")
    sub = p.add_subparsers(dest="command", required=True)
    sub.add_parser("status")
    pi = sub.add_parser("install-openhands")
    pi.add_argument("--index", help=f"PyPI index URL (default: {DEFAULT_INDEX})")
    sub.add_parser("check-orca")
    pa = sub.add_parser("all")
    pa.add_argument("--index", help=f"PyPI index URL (default: {DEFAULT_INDEX})")
    args = p.parse_args()
    if args.command == "status":
        return status(args)
    if args.command == "install-openhands":
        return install_openhands(args)
    if args.command == "check-orca":
        return check_orca(args)
    return max(install_openhands(args), check_orca(args))


if __name__ == "__main__":
    raise SystemExit(main())
