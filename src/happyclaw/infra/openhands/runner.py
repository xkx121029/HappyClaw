"""Isolated runner executed by the OpenHands SDK interpreter.

Invoked as a subprocess by ``OpenHandsEngine`` so the main HappyClaw server
never imports the OpenHands SDK directly. Reads a JSON job from stdin, runs a
single OpenHands Conversation, and prints a JSON result to stdout.

Contract (stdin JSON):
    {
      "task": "...",
      "workspace": "/abs/path",
      "model": "gpt-5.5",
      "api_key": "...",            # optional; falls back to env
      "base_url": "...",           # optional; OpenAI-compatible endpoint
      "max_iterations": 20         # optional
    }

Contract (stdout JSON):
    {"ok": true, "task": "...", "events": [...], "detail": "..."}
    or {"ok": false, "error": "..."}
"""

from __future__ import annotations

import json
import sys
from pathlib import Path


def _run(job: dict) -> dict:
    from openhands.sdk import LLM, Agent, Conversation, Tool  # noqa: PLC0415
    from openhands.tools.file_editor import FileEditorTool  # noqa: PLC0415
    from openhands.tools.terminal import TerminalTool  # noqa: PLC0415

    llm_kwargs: dict[str, object] = {"model": job.get("model") or "gpt-5.5"}
    if job.get("api_key"):
        llm_kwargs["api_key"] = job["api_key"]
    if job.get("base_url"):
        llm_kwargs["base_url"] = job["base_url"]
    llm = LLM(**llm_kwargs)

    agent = Agent(
        llm=llm,
        tools=[
            Tool(name=TerminalTool.name),
            Tool(name=FileEditorTool.name),
        ],
    )
    workspace = str(Path(job["workspace"]).resolve())
    conversation = Conversation(agent=agent, workspace=workspace)
    conversation.send_message(str(job["task"]))
    conversation.run()
    return {
        "ok": True,
        "task": job["task"],
        "workspace": workspace,
        "model": llm_kwargs["model"],
        "detail": "OpenHands conversation completed.",
    }


def main() -> int:
    try:
        job = json.loads(sys.stdin.read())
        result = _run(job)
    except Exception as exc:  # noqa: BLE001 - surface upstream errors as JSON
        result = {"ok": False, "error": f"{type(exc).__name__}: {exc}"}
    print(json.dumps(result, ensure_ascii=False))
    return 0 if result.get("ok") else 1


if __name__ == "__main__":
    raise SystemExit(main())
