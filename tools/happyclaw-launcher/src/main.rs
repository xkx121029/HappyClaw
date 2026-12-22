//! Thin process launcher for HappyClaw.
//!
//! Responsibilities (kept deliberately small):
//!   1. Pick the backend from `HAPPYCLAW_HOST` (Rust `hc` by default, Python
//!      `happyclaw` when requested) and spawn it as a child process.
//!   2. Poll `GET /api/health` until the backend is ready, then emit a
//!      machine-readable readiness line to stdout (used by the desktop shell
//!      / dashboard splash to switch away from the loading screen ASAP).
//!   3. Forward OS signals (SIGINT/SIGTERM) to the child.
//!   4. If the Rust host exits 3 (it declined because `HAPPYCLAW_HOST=python`),
//!      fall back to the Python host and restart the health gate.
//!   5. Passthrough the child's exit code.
//!
//! Design notes:
//!   - std-only, zero external crates -> builds offline, fast, reproducible.
//!   - Pure helpers are unit-tested without spawning real processes.

mod backend;
mod config;
mod health;
mod process;

use backend::{should_fall_back, BackendKind};
use config::Config;
use std::process::{Child, ExitCode};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    let cfg = match Config::parse(&args) {
        Ok(c) => c,
        Err(msg) => {
            eprintln!("happyclaw-launcher: {msg}");
            Config::print_usage();
            return ExitCode::from(2);
        }
    };

    if cfg.help {
        Config::print_usage();
        return ExitCode::SUCCESS;
    }

    match run(cfg) {
        Ok(code) => ExitCode::from(code),
        Err(msg) => {
            eprintln!("happyclaw-launcher: {msg}");
            ExitCode::from(1)
        }
    }
}

fn run(cfg: Config) -> Result<u8, String> {
    let env_host = std::env::var("HAPPYCLAW_HOST").ok();
    let explicit = if cfg.backend_explicit {
        Some(cfg.backend.as_str())
    } else {
        None
    };
    let (kind, exe, warning) = backend::resolve(env_host.as_deref(), explicit);
    if let Some(w) = warning {
        eprintln!("happyclaw-launcher: {w}");
    }
    eprintln!(
        "happyclaw-launcher: backend={} exe={} pipeline={}",
        kind.label(),
        exe,
        pipeline_from_args(&cfg.backend_args)
    );

    // First attempt: the selected backend.
    let exit_code = run_backend(&cfg, &exe, kind)?;

    // Rust host declined (exit 3) -> restart with Python, same home/args.
    if should_fall_back(kind, exit_code) {
        let py_exe = backend::python_fallback_exe(&exe);
        eprintln!(
            "happyclaw-launcher: rust host exited 3 (rollback requested); \
             falling back to python backend '{py_exe}'"
        );
        return run_backend(&cfg, &py_exe, BackendKind::Python);
    }

    Ok(exit_code)
}

/// Spawn one backend, run its health gate, wait for exit, return its code.
fn run_backend(cfg: &Config, exe: &str, kind: BackendKind) -> Result<u8, String> {
    let mut child: Child = process::spawn_backend(cfg, exe)?;
    let pid = child.id();

    if let Some(timeout) = cfg.health_timeout_secs {
        let mode = if cfg.chat_ready {
            health::ReadyMode::ChatReady
        } else {
            health::ReadyMode::Liveness
        };
        match health::wait_until_ready_or_exit(&cfg.health_url(), timeout, mode, &mut child)? {
            health::GateOutcome::Ready(elapsed) => {
                println!(
                    "HAPPYCLAW_READY pid={pid} backend={} elapsed_ms={}",
                    kind.label(),
                    elapsed.as_millis()
                );
            }
            health::GateOutcome::ChildExited(code) => {
                // Child died during the health gate (crash or rollback). It
                // was already reaped by try_wait(), so don't wait() again.
                return Ok(code);
            }
            health::GateOutcome::TimedOut(detail) => {
                eprintln!("happyclaw-launcher: {detail}; backend may still be booting (pid={pid})");
                // Do not kill the child: a slow boot is not a failed boot.
                // Stop waiting and just proxy the remaining lifetime.
            }
        }
    }

    let status = process::wait_with_signals(&mut child)?;
    Ok(process::exit_code(status))
}

/// Extract `--pipeline <value>` from backend args for the log line (best effort).
fn pipeline_from_args(args: &[String]) -> &'static str {
    for (i, a) in args.iter().enumerate() {
        if a == "--pipeline" {
            return match args.get(i + 1).map(String::as_str) {
                Some("native") => "native",
                Some("echo") => "echo",
                _ => "sidecar",
            };
        }
    }
    "sidecar"
}
