# happyclaw-launcher

A thin, dependency-free process launcher for HappyClaw. It wraps the real backend
process and improves **perceived startup time** without touching the Python
codebase or the AI ecosystem.

## Why

Profiling (see `docs/perf/rust-rewrite-vs-lazy-import.md`) showed that HappyClaw's
bottleneck is **startup import time**, not runtime CPU. A full Rust rewrite of
807 files / ~197k lines + the entire Python AI ecosystem is not worth it.
Instead, this launcher does the small, high-value part in Rust:

1. Spawns the backend immediately.
2. Polls `GET /api/health` and emits a machine-readable `HAPPYCLAW_READY` line the
   moment the backend is usable — so the desktop shell / dashboard splash can
   switch away from the loading screen at the earliest correct moment.
3. Two readiness modes:
   - `--chat-ready` (default): wait until the health JSON reports
     `agents_running > 0`, i.e. a chat turn can actually be served.
   - `--liveness-only`: emit READY as soon as health returns 2xx (faster, but
     the agent stack may still be loading).
4. Forwards signals (Unix: SIGINT/SIGTERM via FFI; Windows: console group) and
   passes through the child's exit code.
5. Selects the backend from `HAPPYCLAW_HOST` (Rust `hc` by default) and falls
   back to Python `happyclaw` when the Rust host exits 3 — the agreed rollback
   contract. A child that exits during boot short-circuits the health gate
   immediately rather than waiting out the timeout.

Design: **std-only, zero external crates**. Builds offline, ~257 KB release
binary.

## Build

Requires a Rust toolchain. On this machine it is installed under `E:/rust`
(rustup home `E:/rust/rustup`, cargo home `E:/rust/cargo`), target
`x86_64-pc-windows-gnu`, using the system MinGW gcc as linker.

```bash
# If 'cargo' is not on PATH (rustup shim has no default configured), call the
# toolchain binary directly:
export CARGO="E:/rust/rustup/toolchains/stable-x86_64-pc-windows-gnu/bin/cargo.exe"
cd tools/happyclaw-launcher
"$CARGO" test                 # 22 unit tests
"$CARGO" build --release      # -> target/release/happyclaw-launcher.exe
```

A default toolchain can also be set once with `rustup default stable` so the
`cargo` shim works without the explicit path.

### Rust host location

The Rust host (`hc`) now lives in-tree at `../../rust-host/` (merged from the
standalone `happyclaw-rs` repo). Build it with:

```bash
make build-rust        # from the HappyClaw repo root -> rust-host/target/release/hc(.exe)
```

The launcher finds the backend by the `hc` command name on `PATH` (or an
explicit `--backend <path>`). To run the in-tree binary without installing it:

```bash
export PATH="$PWD/rust-host/target/release:$PATH"
happyclaw-launcher run --port 8097
# or skip PATH entirely:
happyclaw-launcher --backend "$PWD/rust-host/target/release/hc.exe" run --port 8097
```

## Usage

```
happyclaw-launcher [LAUNCHER OPTIONS] [--] [BACKEND ARGS...]

LAUNCHER OPTIONS (before `--`):
  --backend <exe>          Backend executable (explicit; wins over HAPPYCLAW_HOST)
  --host <host>            Health-check host (default: 127.0.0.1)
  --port <port>            Health-check port (default: 8097)
  --health-timeout <secs>  Wait seconds for /api/health; 0 disables (default: 90)
  --chat-ready             Wait until agents_running > 0 (default)
  --liveness-only          Emit READY as soon as health returns 2xx
  --workdir <dir>          Working directory for the backend process
  -h, --help               Show this help

Everything else is forwarded to the backend verbatim.

BACKEND SELECTION:
  HAPPYCLAW_HOST=rust    (default) start the Rust host `hc`
  HAPPYCLAW_HOST=python  start the Python host `happyclaw`
  --backend <exe>        explicit override, wins over the env var
  If the Rust host exits 3, the launcher falls back to Python automatically.
```

Examples:

```bash
happyclaw-launcher --port 8097 -- run --port 8097
happyclaw-launcher --liveness-only --backend happyclaw.exe -- run --port 8097
happyclaw-launcher --workdir E:/HAPPYclaw/HappyClaw/src run --port 8097
HAPPYCLAW_HOST=python happyclaw-launcher run --port 8097
```

The readiness line looks like:

```
HAPPYCLAW_READY pid=12345 backend=rust elapsed_ms=3910
```

Consumers should treat any `HAPPYCLAW_READY` line on stdout as "safe to leave the
splash". If health times out, a warning is printed to stderr but the backend is
**not killed** — a slow boot is not a failed boot, and the launcher keeps
proxying its lifetime and exit code.

## Integrating

The launcher is the **default fused-backend entry** for development: from the
repository root, `make dev-backend` and `make dev` run
`happyclaw-launcher --backend rust-host/target/release/hc(.exe) --port 8088 run --port 8088`
with `HAPPYCLAW_SIDECAR_CMD` pointing at the repo `.venv` Python
(`-m happyclaw.infra.sidecar`), and `make run-fused` starts it alone.

Other consumers can point at it the same way:

- Desktop shell: set the sidecar command to
  `happyclaw-launcher --port <port> -- run --port <port>` and watch stdout for
  `HAPPYCLAW_READY`.
- Service / Docker entrypoint: use it as the container entrypoint with the same
  flags.

`happyclaw run` remains the Python-only host and the rollback target
(`HAPPYCLAW_HOST=python`); it is not removed by the fused entry.

## Fallback

Automatic fallback is built in: when the Rust host refuses to run under
`HAPPYCLAW_HOST=python` it exits with code **3**, and the launcher immediately
restarts with `happyclaw` and re-runs the health gate. The child-exit check runs
on every 250 ms poll, so rollback is detected in well under a second instead of
waiting out the health timeout. The final `HAPPYCLAW_READY` line reports
`backend=python` in that case.

To bypass the launcher entirely (e.g. it misbehaves or Rust is unavailable), run
the backend directly:

```bash
happyclaw run --port 8097
```

The launcher is a thin convenience layer; it holds no state and owns no logic
the backend cannot do without.

## Verification

```bash
"$CARGO" test                            # unit tests
python tools/happyclaw-launcher/smoke_test.py # end-to-end: chat-ready vs liveness-only timing
```

The smoke test spins up a fake `/api/health` whose `agents_running` flips to 1
after 2.5s, then asserts `chat-ready` waits for it while `liveness-only` does
not. Last run: chat-ready 3910ms, liveness-only 1254ms (PASS).
