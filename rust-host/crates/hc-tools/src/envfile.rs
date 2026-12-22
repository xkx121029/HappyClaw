//! `<home>/env` — the dotenv file inherited by every agent.
//!
//! Mirrors `infra/utils/env_file.py` + the shell-owned key rules from
//! `infra/desktop.py`. Reading and formatting are pure functions so a save/load
//! roundtrip can be asserted without touching the process environment.

use std::collections::BTreeMap;
use std::env;
use std::path::{Path, PathBuf};

/// Keys pinned by the desktop shell; a settings-page write must not flip them.
pub const SHELL_OWNED_ENV_KEYS: &[&str] = &[
    "HAPPYCLAW_DESKTOP_SHELL",
    "HAPPYCLAW_DESKTOP",
    "HAPPYCLAW_GREEN_PACKAGES",
    "HAPPYCLAW_BIND_HOST",
    "HAPPYCLAW_PORT",
    "HAPPYCLAW_HOME",
    "PYTHONNOUSERSITE",
];

/// Product decisions the desktop shell makes on the user's behalf.
pub const SHELL_POLICY_ENV_KEYS: &[&str] = &["HAPPYCLAW_REQUIRE_SETUP_PASSWORD"];

/// Web-search tools register from these keys, so changing one reloads agents.
pub const SEARCH_ENV_KEYS: &[&str] = &[
    "TAVILY_API_KEY",
    "BRAVE_API_KEY",
    "DEEPSEEK_API_KEY",
    "GOOGLE_API_KEY",
    "GOOGLE_CSE_ID",
    "MOONSHOT_API_KEY",
    "TENCENTCLOUD_WSA_APIKEY",
];

pub fn env_file_path(root: &Path) -> PathBuf {
    root.join("env")
}

pub fn desktop_shell_enabled() -> bool {
    match env::var("HAPPYCLAW_DESKTOP_SHELL") {
        Ok(raw) => matches!(
            raw.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        ),
        Err(_) => false,
    }
}

/// `desktop.py::shell_owned_env_key`.
pub fn shell_owned_env_key(key: &str) -> bool {
    if SHELL_OWNED_ENV_KEYS.contains(&key) {
        return true;
    }
    desktop_shell_enabled() && SHELL_POLICY_ENV_KEYS.contains(&key)
}

/// `^[A-Za-z_][A-Za-z0-9_]*$`
pub fn is_valid_key(key: &str) -> bool {
    let mut chars = key.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphabetic() || first == '_' => {}
        _ => return false,
    }
    chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

fn looks_like_assignment(line: &str) -> bool {
    let mut raw = line.trim();
    if raw.is_empty() || raw.starts_with('#') {
        return false;
    }
    if let Some(rest) = raw.strip_prefix("export ") {
        raw = rest.trim();
    }
    let Some((key, _)) = raw.split_once('=') else {
        return false;
    };
    is_valid_key(key.trim())
}

/// `env_file.py::parse_env_text` — supports `export ` prefixes, quoted values
/// spanning lines, and the two escapes `format_env_file` writes.
pub fn parse_env_text(text: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut index = 0;
    while index < lines.len() {
        let mut line = lines[index].trim().to_string();
        index += 1;
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("export ") {
            line = rest.trim().to_string();
        }
        let Some((key, value_part)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim().to_string();
        if key.is_empty() || !is_valid_key(&key) {
            continue;
        }
        let mut value = value_part.trim().to_string();
        let first = value.chars().next();
        if let Some(quote) = first {
            if (quote == '"' || quote == '\'') && !value[1..].contains(quote) {
                while index < lines.len() && !value[1..].contains(quote) {
                    if looks_like_assignment(lines[index]) {
                        break;
                    }
                    value = format!("{}\n{}", value, lines[index]);
                    index += 1;
                }
                value = value.trim().to_string();
            }
        }
        if value.len() >= 2 {
            let bytes: Vec<char> = value.chars().collect();
            let quote = bytes[0];
            if (quote == '"' || quote == '\'') && bytes[bytes.len() - 1] == quote {
                let inner: String = bytes[1..bytes.len() - 1].iter().collect();
                value = if quote == '"' && inner.contains('\\') {
                    unescape_double_quoted(&inner)
                } else {
                    inner
                };
            }
        }
        out.insert(key, value);
    }
    out
}

fn unescape_double_quoted(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    let mut out = String::with_capacity(value.len());
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '\\' && i + 1 < chars.len() && (chars[i + 1] == '"' || chars[i + 1] == '\\') {
            out.push(chars[i + 1]);
            i += 2;
        } else {
            out.push(ch);
            i += 1;
        }
    }
    out
}

/// `env_file.py::format_env_file`.
pub fn format_env_file(values: &BTreeMap<String, String>) -> String {
    let mut lines: Vec<String> = Vec::new();
    for (key, value) in values {
        if !is_valid_key(key) {
            continue;
        }
        if value.is_empty() {
            lines.push(format!("{key}="));
        } else if value
            .chars()
            .any(|ch| ch.is_whitespace() || matches!(ch, '#' | '"' | '\'' | '\\'))
        {
            let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
            lines.push(format!("{key}=\"{escaped}\""));
        } else {
            lines.push(format!("{key}={value}"));
        }
    }
    if lines.is_empty() {
        return String::new();
    }
    format!("{}\n", lines.join("\n"))
}

pub fn load_env_file(path: &Path) -> BTreeMap<String, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => parse_env_text(&text),
        Err(_) => BTreeMap::new(),
    }
}

pub fn save_env_file(path: &Path, values: &BTreeMap<String, String>) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, format_env_file(values))
}

/// `env_file.py::apply_env_file_replace` — mirror the file into the process
/// environment and drop keys that left it. Shell-owned keys are never applied.
pub fn apply_env_file_replace(path: &Path, previous: &BTreeMap<String, String>) {
    let values = load_env_file(path);
    for key in previous.keys() {
        if !values.contains_key(key) && !shell_owned_env_key(key) {
            env::remove_var(key);
        }
    }
    for (key, value) in &values {
        if shell_owned_env_key(key) {
            continue;
        }
        env::set_var(key, value);
    }
}

/// `env_file.py::search_env_changed`.
pub fn search_env_changed(
    previous: &BTreeMap<String, String>,
    next: &BTreeMap<String, String>,
) -> bool {
    SEARCH_ENV_KEYS.iter().any(|key| {
        previous.get(*key).map(String::as_str).unwrap_or("")
            != next.get(*key).map(String::as_str).unwrap_or("")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    #[test]
    fn keys_follow_the_python_regex() {
        assert!(is_valid_key("OPENAI_API_KEY"));
        assert!(is_valid_key("_x1"));
        assert!(!is_valid_key("1X"));
        assert!(!is_valid_key("A-B"));
        assert!(!is_valid_key(""));
    }

    #[test]
    fn format_then_parse_roundtrips_quoting_and_escapes() {
        let values = map(&[
            ("PLAIN", "abc"),
            ("EMPTY", ""),
            ("SPACED", "a b"),
            ("WINDOWS", r"C:\Users\linch"),
            ("QUOTED", r#"say "hi""#),
        ]);
        let text = format_env_file(&values);
        assert!(text.contains("PLAIN=abc\n"));
        assert!(text.contains("EMPTY=\n"));
        assert!(text.contains("SPACED=\"a b\"\n"));
        assert!(text.contains(r#"WINDOWS="C:\\Users\\linch""#));
        assert_eq!(parse_env_text(&text), values);
    }

    #[test]
    fn parser_accepts_export_prefix_multiline_and_comments() {
        let text = "# comment\nexport A=1\nB=\"line1\nline2\"\nC=last\n";
        let parsed = parse_env_text(text);
        assert_eq!(parsed.get("A").map(String::as_str), Some("1"));
        assert_eq!(parsed.get("B").map(String::as_str), Some("line1\nline2"));
        assert_eq!(parsed.get("C").map(String::as_str), Some("last"));
    }

    #[test]
    fn shell_owned_keys_and_search_change_detection() {
        assert!(shell_owned_env_key("HAPPYCLAW_PORT"));
        assert!(!shell_owned_env_key("OPENAI_API_KEY"));
        let before = map(&[("TAVILY_API_KEY", "a")]);
        let after = map(&[("TAVILY_API_KEY", "b")]);
        assert!(search_env_changed(&before, &after));
        assert!(!search_env_changed(&before, &before));
        assert!(!search_env_changed(
            &map(&[("X", "1")]),
            &map(&[("X", "2")])
        ));
    }

    #[test]
    fn save_and_load_use_the_same_file() {
        let dir = env::temp_dir().join(format!("hc-env-{}", hc_core::ids::new_ulid()));
        let path = env_file_path(&dir);
        let values = map(&[("B", "2"), ("A", "1")]);
        save_env_file(&path, &values).expect("save");
        assert_eq!(load_env_file(&path), values);
        let text = std::fs::read_to_string(&path).expect("read");
        assert!(text.starts_with("A=1\n"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
