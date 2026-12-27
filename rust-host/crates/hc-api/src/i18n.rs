//! Embedded i18n bundles (`data/i18n/*.json`, byte-identical mirrors of
//! `HappyClaw/src/happyclaw/i18n/*.json`).
//!
//! Only lookup is implemented: dot-path resolution with an `en` fallback, exactly
//! like `i18n/loader.py::lookup`. Python's `tr()` also formats `{name}`
//! placeholders; the Rust host returns the raw string because the caller passes
//! concrete text in every path it currently serves.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde_json::Value;

const ZH: &str = include_str!("../../../data/i18n/zh.json");
const EN: &str = include_str!("../../../data/i18n/en.json");

fn zh_table() -> &'static Value {
    static TABLE: OnceLock<Value> = OnceLock::new();
    TABLE.get_or_init(|| serde_json::from_str(ZH).unwrap_or(Value::Null))
}

fn en_table() -> &'static Value {
    static TABLE: OnceLock<Value> = OnceLock::new();
    TABLE.get_or_init(|| serde_json::from_str(EN).unwrap_or(Value::Null))
}

fn table(locale: &str) -> &'static Value {
    if locale == "zh" {
        zh_table()
    } else {
        en_table()
    }
}

fn resolve<'a>(node: &'a Value, key: &str) -> Option<&'a str> {
    let mut current = node;
    for part in key.split('.') {
        current = current.get(part)?;
    }
    current.as_str()
}

/// `i18n/loader.py::lookup` — locale first, then `en`.
pub fn lookup(key: &str, locale: &str) -> Option<String> {
    if let Some(text) = resolve(table(locale), key) {
        return Some(text.to_string());
    }
    if locale != "en" {
        return resolve(en_table(), key).map(str::to_string);
    }
    None
}

/// `i18n/domains/errors.py::error_message`.
pub fn error_message(code: &str, locale: &str) -> Option<String> {
    lookup(&format!("errors.{code}"), locale)
}

/// `i18n/domains/tools.py::all_tool_labels` — the flat `tools` map.
pub fn tool_labels(locale: &str) -> BTreeMap<String, String> {
    flat_labels("tools", locale)
}

/// `i18n/domains/skills.py::all_skill_labels` — the flat `skills` map.
pub fn skill_labels(locale: &str) -> BTreeMap<String, String> {
    flat_labels("skills", locale)
}

fn flat_labels(section: &str, locale: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for table in [table(locale), en_table()] {
        if let Some(map) = table.get(section).and_then(Value::as_object) {
            for (name, label) in map {
                if let Some(text) = label.as_str() {
                    out.entry(name.clone()).or_insert_with(|| text.to_string());
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_error_messages_in_both_locales() {
        let zh = error_message("NOT_FOUND", "zh").expect("zh message");
        let en = error_message("NOT_FOUND", "en").expect("en message");
        assert!(!zh.is_empty() && !en.is_empty());
        assert_ne!(zh, en);
    }

    #[test]
    fn tool_and_skill_labels_match_the_python_counts() {
        // Python: all_tool_labels -> 65 entries, all_skill_labels -> 14.
        // 工具目录从 55 项扩充后，i18n 的 tools 段同步为 65 条（zh/en 一致）。
        assert_eq!(tool_labels("zh").len(), 65);
        assert_eq!(skill_labels("zh").len(), 14);
        assert_eq!(tool_labels("en").len(), 65);
        assert_eq!(
            tool_labels("zh").get("read_file").map(String::as_str),
            Some("读取文件")
        );
    }

    #[test]
    fn unknown_keys_fall_back_to_english_then_none() {
        assert!(lookup("does.not.exist", "zh").is_none());
    }
}
