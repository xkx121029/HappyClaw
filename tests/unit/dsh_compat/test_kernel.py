from __future__ import annotations

import json
import shutil
import subprocess
from pathlib import Path

import pytest

from happyclaw.infra.dsh.compat.registry import DshCompatRegistry

NODE_DIR = Path(__file__).resolve().parents[3] / "src/happyclaw/infra/dsh/compat/node"


def _node_binary() -> str:
    node = shutil.which("node") or shutil.which("node.exe")
    if node is None:
        pytest.skip("node executable is required for the in-process kernel tests")
    return node


def test_vendored_cordis_kernel_is_real_and_singleton() -> None:
    """kernel.mjs boots the vendored Cordis 4.2.0 Context, and plugins importing
    ``@deepseek-ai/cordis`` through loader-hooks share the exact same Context class."""
    pkg = json.loads(
        (NODE_DIR / "vendor/node_modules/@deepseek-ai/cordis/package.json").read_text(
            encoding="utf-8"
        )
    )
    assert pkg["name"] == "@deepseek-ai/cordis"
    assert pkg["version"] == "4.2.0"

    script = f"""
import {{ register }} from "node:module";
register({json.dumps(NODE_DIR.as_uri() + "/loader-hooks.mjs")}, import.meta.url);
const {{ createKernel }} = await import({json.dumps((NODE_DIR / "kernel.mjs").as_uri())});
const {{ ctx, info }} = createKernel({{ services: {{ demoService: {{ value: 42 }} }} }});
const cordis = await import("@deepseek-ai/cordis");
const real = await import({json.dumps((NODE_DIR / "vendor/node_modules/@deepseek-ai/cordis/lib/index.js").as_uri())});
process.stdout.write(JSON.stringify({{
  name: info.name,
  version: info.version,
  mode: info.mode,
  value: ctx.get("demoService", false).value,
  sameContext: cordis.Context === real.Context,
}}) + "\\n");
"""
    proc = subprocess.run(
        [_node_binary(), "--input-type=module", "-e", script],
        capture_output=True,
        text=True,
        timeout=30,
        check=True,
    )
    payload = json.loads(proc.stdout.strip().splitlines()[-1])
    assert payload == {
        "name": "@deepseek-ai/cordis",
        "version": "4.2.0",
        "mode": "in-process",
        "value": 42,
        "sameContext": True,
    }


def _install_plugin(root: Path, name: str, code: str, *, esm: bool = False) -> None:
    package = root / "dsh" / name / "1.0.0"
    (package / "lib").mkdir(parents=True)
    manifest: dict[str, object] = {"name": name, "version": "1.0.0", "main": "lib/index.js"}
    if esm:
        manifest["type"] = "module"
    (package / "package.json").write_text(json.dumps(manifest), encoding="utf-8")
    (root / "dsh" / name / "index.json").write_text(
        json.dumps({"current": {"version": "1.0.0"}}), encoding="utf-8"
    )
    (package / "lib" / "index.js").write_text(code, encoding="utf-8")


CJS_PLUGIN = """
const { defineTool } = require("@deepseek-ai/dsh-tools");
module.exports = {
  name: "dsh-kernel-cjs",
  inject: ["tools", "webServer"],
  apply(ctx) {
    ctx.tools.register(defineTool({
      name: "kernel_echo",
      description: "echo text via real dsh defineTool",
      parameters: { text: { type: "string", required: true, description: "text" } },
      output: {
        schema: { type: "string" },
        render: (_args, value) => [{ type: "text", text: String(value) }],
      },
      async execute(args) { return "echo:" + args.text; },
    }));
    ctx.webServer.register({
      method: "GET",
      path: "/kernel-ping",
      handler(_req, res) { res.json({ pong: true }); },
    });
    ctx.provide("kernelSmoke", { ok: true });
  },
};
"""

UNKNOWN_INJECT_PLUGIN = """
module.exports = {
  name: "dsh-any-inject",
  inject: ["workspaces", "remote.pluginManager", "tools", "someFutureService"],
  apply(ctx) {
    ctx.get("workspaces").list();
    ctx.get("someFutureService").ping();
    ctx.provide("anyInjectApplied", { ok: true });
  },
};
"""

ESM_PLUGIN = """
import { defineTool } from "@deepseek-ai/dsh-tools";
import z from "@deepseek-ai/schemastery";
export function apply(ctx) {
  ctx.tools.register(defineTool({
    name: "esm_upper",
    description: "uppercase via ESM import",
    parameters: { text: { type: "string", required: true } },
    output: {
      schema: { type: "string" },
      render: (_args, value) => [{ type: "text", text: String(value) }],
    },
    async execute(args) { return args.text.toUpperCase(); },
  }));
  ctx.provide("esmSchemastery", typeof z);
}
"""


@pytest.fixture
def kernel_market(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Path:
    root = tmp_path / "market"
    _install_plugin(root, "dsh-kernel-cjs", CJS_PLUGIN)
    _install_plugin(root, "dsh-kernel-esm", ESM_PLUGIN, esm=True)
    _install_plugin(root, "dsh-any-inject", UNKNOWN_INJECT_PLUGIN)
    monkeypatch.setenv("HAPPYCLAW_DSH_MARKET_ROOT", str(root))
    monkeypatch.setenv("HAPPYCLAW_DSH_COMPAT", "1")
    monkeypatch.setenv("HAPPYCLAW_DSH_COMPAT_PLUGINS", "dsh:*")
    return root


def test_cjs_plugin_mounts_on_real_kernel_without_dsh_process(kernel_market: Path) -> None:
    registry = DshCompatRegistry()
    try:
        state = registry.start("dsh:dsh-kernel-cjs")
        assert state.host_state == "mounted", state.error
        assert state.kernel["name"] == "@deepseek-ai/cordis"
        assert state.kernel["version"] == "4.2.0"
        assert state.kernel["mode"] == "in-process"

        # The runtime is hosted by ``node runner.mjs`` (in-process Cordis), never a dsh binary.
        status = registry.status()
        assert status["kernel"]["mode"] == "in-process"
        assert "node" in Path(status["node"]).name.lower()

        called = registry.call_tool("dsh:dsh-kernel-cjs", "kernel_echo", {"text": "hi"})
        assert called == {"ok": True, "result": "echo:hi"}

        # Real @deepseek-ai/dsh-tools schema validation rejects missing required args.
        invalid = registry.call_tool("dsh:dsh-kernel-cjs", "kernel_echo", {})
        assert invalid["ok"] is False
        assert "ToolArgsError" in invalid["message"]
        assert state.published.get("kernelSmoke") == {"type": "object", "keys": ["ok"]}

        http = registry.dispatch_http("dsh:dsh-kernel-cjs", method="GET", path="/kernel-ping")
        assert http["status"] == 200
        assert json.loads(http["body"]) == {"pong": True}
    finally:
        registry.shutdown_all()


def test_esm_plugin_imports_vendor_dsh_tools_and_schemastery(kernel_market: Path) -> None:
    registry = DshCompatRegistry()
    try:
        state = registry.start("dsh:dsh-kernel-esm")
        assert state.host_state == "mounted", state.error
        assert state.kernel["mode"] == "in-process"
        called = registry.call_tool("dsh:dsh-kernel-esm", "esm_upper", {"text": "abc"})
        assert called["ok"] is True, called
        assert called["result"] == "ABC"
        assert state.published.get("esmSchemastery") == "function"
    finally:
        registry.shutdown_all()


def test_arbitrary_inject_declarations_do_not_block_apply(kernel_market: Path) -> None:
    """Any DSH service name a bundle injects gets a refusal facade so Cordis
    keeps the fiber active and ``apply()`` still executes; touched gaps are
    reported with stable reason codes instead of silently disappearing."""
    registry = DshCompatRegistry()
    try:
        state = registry.start("dsh:dsh-any-inject")
        assert state.host_state == "mounted", state.error
        assert state.code == "OK"
        assert state.published.get("anyInjectApplied") == {"type": "object", "keys": ["ok"]}
        assert "service:workspaces.list:HOST_SERVICE_UNAVAILABLE" in state.unsupported
        assert "service:someFutureService.ping:HOST_SERVICE_UNAVAILABLE" in state.unsupported
    finally:
        registry.shutdown_all()
