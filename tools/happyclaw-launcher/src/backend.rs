//! Backend selection (`HAPPYCLAW_HOST`) and rollback policy.
//!
//! Pure functions only — unit-testable without spawning processes.
//!
//! Contract with the Rust host (`hc`):
//!   - `HAPPYCLAW_HOST=rust` (or unset) -> run the Rust host (`hc` / `hc.exe`).
//!   - `HAPPYCLAW_HOST=python` -> run the original Python host (`happyclaw`).
//!   - The Rust host exits with code **3** when it sees `HAPPYCLAW_HOST=python`
//!     (it refuses to run so the two hosts never share one home at once).
//!     The launcher treats that as the signal to fall back to Python.

/// Which backend the launcher should actually start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackendKind {
    Rust,
    Python,
}

impl BackendKind {
    pub fn label(self) -> &'static str {
        match self {
            BackendKind::Rust => "rust",
            BackendKind::Python => "python",
        }
    }

    /// Default executable for this backend.
    pub fn default_exe(self) -> &'static str {
        match self {
            BackendKind::Rust => "hc",
            BackendKind::Python => "happyclaw",
        }
    }

    /// Exit code emitted by the Rust host when it declines to run.
    pub fn rollback_exit_code() -> u8 {
        3
    }
}

/// Infer the backend kind from an explicitly supplied executable name.
/// Recognises `hc`, `hc.exe`, and absolute paths ending in `hc.exe`.
fn kind_from_exe(exe: &str) -> BackendKind {
    let name = exe
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(exe)
        .to_ascii_lowercase();
    let stem = name.strip_suffix(".exe").unwrap_or(&name);
    if stem == "hc" {
        BackendKind::Rust
    } else {
        BackendKind::Python
    }
}

/// Full resolution: pick backend kind + executable.
///
/// - Explicit `--backend <exe>` always wins (backward compatibility).
/// - Otherwise `HAPPYCLAW_HOST`: `python`/`py` -> Python, unset/empty/`rust`
///   -> Rust (new default), anything else -> Rust with a warning.
///
/// Returns `(kind, executable, warning)`.
pub fn resolve(
    env_host: Option<&str>,
    explicit_backend: Option<&str>,
) -> (BackendKind, String, Option<String>) {
    if let Some(exe) = explicit_backend {
        let kind = kind_from_exe(exe);
        return (kind, exe.to_string(), None);
    }
    let host = env_host.map(str::trim).unwrap_or("");
    if host.is_empty() || host.eq_ignore_ascii_case("rust") {
        return (
            BackendKind::Rust,
            BackendKind::Rust.default_exe().to_string(),
            None,
        );
    }
    if host.eq_ignore_ascii_case("python") || host.eq_ignore_ascii_case("py") {
        return (
            BackendKind::Python,
            BackendKind::Python.default_exe().to_string(),
            None,
        );
    }
    (
        BackendKind::Rust,
        BackendKind::Rust.default_exe().to_string(),
        Some(format!(
            "HAPPYCLAW_HOST={host:?} unrecognised; expected `rust` or `python`, using rust"
        )),
    )
}

/// Build the Python fallback executable from an existing (possibly Rust) exe.
/// Used when the Rust host exits 3 and we restart with Python.
pub fn python_fallback_exe(current_exe: &str) -> String {
    if kind_from_exe(current_exe) == BackendKind::Python {
        return current_exe.to_string();
    }
    BackendKind::Python.default_exe().to_string()
}

/// Given the chosen backend and the child's exit code, decide whether to
/// fall back to Python and restart the health gate.
pub fn should_fall_back(kind: BackendKind, exit_code: u8) -> bool {
    kind == BackendKind::Rust && exit_code == BackendKind::rollback_exit_code()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_rust_hc() {
        for host in [None, Some(""), Some("  "), Some("rust")] {
            let (kind, exe, w) = resolve(host, None);
            assert_eq!(kind, BackendKind::Rust);
            assert_eq!(exe, "hc");
            assert!(w.is_none());
        }
    }

    #[test]
    fn python_env_selects_python_happyclaw() {
        for host in [Some("python"), Some(" PYTHON "), Some("py")] {
            let (kind, exe, _) = resolve(host, None);
            assert_eq!(kind, BackendKind::Python);
            assert_eq!(exe, "happyclaw");
        }
    }

    #[test]
    fn unknown_env_warns_but_stays_rust() {
        let (kind, exe, warning) = resolve(Some("go"), None);
        assert_eq!(kind, BackendKind::Rust);
        assert_eq!(exe, "hc");
        assert!(warning.unwrap().contains("HAPPYCLAW_HOST"));
    }

    #[test]
    fn explicit_backend_wins_over_env() {
        let (kind, exe, _) = resolve(Some("python"), Some("hc.exe"));
        assert_eq!(kind, BackendKind::Rust);
        assert_eq!(exe, "hc.exe");
        let (kind, exe, _) = resolve(Some("rust"), Some("happyclaw.exe"));
        assert_eq!(kind, BackendKind::Python);
        assert_eq!(exe, "happyclaw.exe");
    }

    #[test]
    fn infers_kind_from_path() {
        assert_eq!(kind_from_exe(r"C:\tools\hc.exe"), BackendKind::Rust);
        assert_eq!(kind_from_exe(r"/opt/happyclaw/bin/hc"), BackendKind::Rust);
        assert_eq!(
            kind_from_exe(r"C:\venv\Scripts\happyclaw.exe"),
            BackendKind::Python
        );
    }

    #[test]
    fn python_fallback_from_rust() {
        assert_eq!(python_fallback_exe("hc.exe"), "happyclaw");
        assert_eq!(python_fallback_exe(r"C:\tools\hc.exe"), "happyclaw");
        assert_eq!(python_fallback_exe("happyclaw.exe"), "happyclaw.exe");
    }

    #[test]
    fn fallback_only_on_rust_exit_3() {
        assert!(should_fall_back(BackendKind::Rust, 3));
        assert!(!should_fall_back(BackendKind::Rust, 0));
        assert!(!should_fall_back(BackendKind::Rust, 1));
        assert!(!should_fall_back(BackendKind::Python, 3));
    }
}
