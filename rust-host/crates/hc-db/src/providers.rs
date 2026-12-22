//! `providers` repository — read-only side of the model catalogue.
//!
//! The Python host owns writes (`api/routers/providers.py`); the native Rust turn
//! pipeline only needs to *read* the same rows so both hosts resolve the same
//! `provider/model` references. JSON columns are parsed lazily by [`ProviderRow`].

use hc_core::Result;
use rusqlite::{Connection, OptionalExtension};
use serde_json::{Map, Value};

use crate::map_db_err;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderRow {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub base_url: Option<String>,
    pub api_key: Option<String>,
    pub extra_json: Option<String>,
    pub models_json: Option<String>,
    pub note: Option<String>,
    pub enabled: bool,
}

const COLUMNS: &str = "id, name, kind, base_url, api_key, extra_json, models_json, note, enabled";

fn row_from(row: &rusqlite::Row<'_>) -> rusqlite::Result<ProviderRow> {
    Ok(ProviderRow {
        id: row.get(0)?,
        name: row.get(1)?,
        kind: row.get(2)?,
        base_url: row.get(3)?,
        api_key: row.get(4)?,
        extra_json: row.get(5)?,
        models_json: row.get(6)?,
        note: row.get(7)?,
        enabled: row.get::<_, Option<i64>>(8)?.unwrap_or(1) != 0,
    })
}

impl ProviderRow {
    /// `models_json` as an array. Malformed or missing JSON yields an empty list,
    /// matching `ProviderRow.get_models()` on the Python side.
    pub fn models(&self) -> Vec<Value> {
        self.models_json
            .as_deref()
            .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
            .and_then(|value| value.as_array().cloned())
            .unwrap_or_default()
    }

    /// `extra_json` as an object (`purpose`, `headers`, `stream_usage`).
    pub fn extra(&self) -> Map<String, Value> {
        self.extra_json
            .as_deref()
            .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default()
    }
}

/// Every provider, oldest first (the order the Python picker uses).
pub fn list(conn: &Connection) -> Result<Vec<ProviderRow>> {
    let mut stmt = conn
        .prepare(&format!("SELECT {COLUMNS} FROM providers ORDER BY id ASC"))
        .map_err(map_db_err)?;
    let rows = stmt
        .query_map([], |row| row_from(row))
        .map_err(map_db_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(map_db_err)?;
    Ok(rows)
}

pub fn get_by_name(conn: &Connection, name: &str) -> Result<Option<ProviderRow>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM providers WHERE name = ?1"),
        [name],
        |row| row_from(row),
    )
    .optional()
    .map_err(map_db_err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Db;

    fn insert(conn: &Connection, name: &str, kind: &str, models: &str, enabled: bool) {
        conn.execute(
            "INSERT INTO providers (name, kind, base_url, api_key, extra_json, models_json,
                                    note, enabled, created_at, updated_at)
             VALUES (?1, ?2, 'https://api.example.test/v1', 'sk-test', ?3, ?4, NULL, ?5, 0, 0)",
            rusqlite::params![
                name,
                kind,
                r#"{"purpose":"chat","headers":{"X-Tenant":"a"}}"#,
                models,
                i64::from(enabled)
            ],
        )
        .expect("insert provider");
    }

    #[test]
    fn lists_rows_and_parses_json_columns() {
        let db = Db::open_in_memory().expect("open");
        db.with(|conn| {
            insert(
                conn,
                "openai",
                "openai",
                r#"[{"id":"gpt-4o","enabled":true}]"#,
                true,
            );
            insert(conn, "off", "openai", "not-json", false);
            let rows = list(conn)?;
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0].name, "openai");
            assert!(rows[0].enabled);
            assert_eq!(rows[0].models().len(), 1);
            assert_eq!(rows[0].models()[0]["id"], "gpt-4o");
            assert_eq!(rows[0].extra()["purpose"], "chat");
            assert_eq!(rows[0].extra()["headers"]["X-Tenant"], "a");
            assert!(rows[0].note.is_none());
            // Malformed models_json is not an error: it reads as "no models".
            assert!(rows[1].models().is_empty());
            assert!(!rows[1].enabled);
            Ok(())
        })
        .expect("list");
    }

    #[test]
    fn lookup_by_name_returns_none_for_unknown() {
        let db = Db::open_in_memory().expect("open");
        db.with(|conn| {
            insert(conn, "anthropic", "anthropic", "[]", true);
            let row = get_by_name(conn, "anthropic")?.expect("row");
            assert_eq!(row.kind, "anthropic");
            assert_eq!(row.base_url.as_deref(), Some("https://api.example.test/v1"));
            assert!(get_by_name(conn, "missing")?.is_none());
            Ok(())
        })
        .expect("lookup");
    }
}
