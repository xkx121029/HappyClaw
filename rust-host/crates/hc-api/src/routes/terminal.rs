//! `api/routers/terminal.py::terminal_context` — system context for the AI
//! terminal panel.
//!
//! Only the context read is mounted. `WS /agents/{id}/terminal/ws` is a PTY
//! bridge (ConPTY on Windows, `pty`/`termios` on POSIX) and stays in the Python
//! sidecar; the dashboard degrades exactly as it does on a Windows Python
//! install, where `terminal_supported` is `false` with the same reason string.

use std::collections::HashMap;
use std::path::PathBuf;

use axum::extract::{Path, Query, State};
use axum::Json;
use hc_db::agents;
use serde_json::{json, Value};

use crate::error::ApiError;
use crate::state::AppState;

/// Verbatim from `terminal.py::_TERMINAL_UNSUPPORTED_REASON`.
const UNSUPPORTED_WINDOWS: &str = "Interactive web terminal is not supported on Windows. \
Use Linux or macOS, or run commands via the agent chat interface.";

/// `terminal.py::terminal_supported` — the PTY needs `pty` + `termios` + `fcntl`.
fn terminal_supported() -> (bool, &'static str) {
    if cfg!(windows) {
        return (false, UNSUPPORTED_WINDOWS);
    }
    (true, "")
}

/// `terminal.py::_detect_shell`.
fn detect_shell() -> String {
    if cfg!(windows) {
        if let Ok(comspec) = std::env::var("COMSPEC") {
            let comspec = comspec.trim().to_string();
            if !comspec.is_empty() && PathBuf::from(&comspec).is_file() {
                return comspec;
            }
        }
        let root = std::env::var("SYSTEMROOT").unwrap_or_else(|_| r"C:\Windows".to_string());
        let powershell = format!(r"{root}\System32\WindowsPowerShell\v1.0\powershell.exe");
        if PathBuf::from(&powershell).is_file() {
            return powershell;
        }
        return "cmd.exe".to_string();
    }
    let usable = |path: &str| {
        let name = path
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(path)
            .to_ascii_lowercase();
        !matches!(name.as_str(), "nologin" | "false" | "true" | "sync")
            && !path.is_empty()
            && PathBuf::from(path).exists()
    };
    if let Ok(shell) = std::env::var("SHELL") {
        let shell = shell.trim().to_string();
        if usable(&shell) {
            return shell;
        }
    }
    for candidate in ["/bin/bash", "/bin/sh"] {
        if usable(candidate) {
            return candidate.to_string();
        }
    }
    "/bin/bash".to_string()
}

fn distro_name() -> String {
    if !cfg!(target_os = "linux") {
        return String::new();
    }
    let Ok(text) = std::fs::read_to_string("/etc/os-release") else {
        return String::new();
    };
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("PRETTY_NAME=") {
            return rest.trim().trim_matches('"').to_string();
        }
    }
    String::new()
}

/// `platform.system()` spelling; Rust reports lowercase `consts::OS`.
fn os_name() -> &'static str {
    if cfg!(windows) {
        "Windows"
    } else if cfg!(target_os = "macos") {
        "Darwin"
    } else {
        "Linux"
    }
}

/// `platform.system() + " " + platform.release() + " " + platform.machine()`.
///
/// The kernel release (`platform.release()`) needs a `uname` syscall the host
/// does not make, so the string carries the system and the machine only; the
/// panel prints it as a caption, not as a parseable triple.
fn os_string() -> String {
    format!("{} {}", os_name(), std::env::consts::ARCH)
}

fn hostname() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_default()
}

fn username() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_default()
}

pub async fn terminal_context(
    State(state): State<AppState>,
    Path(agent_id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Json<Value>, ApiError> {
    let row = state
        .db
        .with(|conn| agents::get(conn, &agent_id))?
        .ok_or_else(|| ApiError::code_zh("AGENT_NOT_FOUND", "no agents for user"))?;

    let cfg = state
        .db
        .with(|conn| agents::get(conn, &agent_id))?
        .map(|row| hc_tools::agent_config(&row))
        .unwrap_or_default();
    let configured_workspace = cfg
        .get("workspace_dir")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string);

    let workspace_dir = match params.get("thread_id").filter(|id| !id.trim().is_empty()) {
        Some(thread_id) => thread_workspace(&state, &agent_id, thread_id)
            .unwrap_or_else(|| agent_workspace(&state, &agent_id)),
        None => configured_workspace.unwrap_or_else(|| agent_workspace(&state, &agent_id)),
    };

    let (supported, reason) = terminal_supported();
    Ok(Json(json!({
        "os": os_string(),
        "distro": distro_name(),
        "shell": detect_shell(),
        "hostname": hostname(),
        "username": username(),
        "workspace_dir": workspace_dir,
        "agent_id": row.agent_id,
        "agent_name": row.name,
        "terminal_supported": supported,
        "terminal_unsupported_reason": reason,
    })))
}

/// `registry.thread_workspace_path` — a conversation's project/own workspace.
fn thread_workspace(state: &AppState, agent_id: &str, thread_id: &str) -> Option<String> {
    let thread = state
        .db
        .with(|conn| hc_db::threads::get(conn, thread_id))
        .ok()
        .flatten()?;
    if thread.agent_id != agent_id {
        return None;
    }
    let dir = thread.workspace_dir?.trim().to_string();
    if dir.is_empty() {
        None
    } else {
        Some(dir)
    }
}

/// `paths.ensure_agent_workspace` — `<home>/agents/<agent_id>`, created.
fn agent_workspace(state: &AppState, agent_id: &str) -> String {
    let dir = state.config.layout.root().join("agents").join(agent_id);
    let _ = std::fs::create_dir_all(&dir);
    dir.to_string_lossy().to_string()
}

pub fn routes() -> axum::Router<AppState> {
    use axum::routing::get;
    axum::Router::new().route(
        "/api/agents/{agent_id}/terminal/context",
        get(terminal_context),
    )
}
