//! `settings` (key/value) and `audit_log` repositories.
//!
//! `settings` is the flat `key TEXT PRIMARY KEY` table created by migration 001;
//! `audit_log` is append-only and never read by the HTTP surface (it exists for
//! `hc doctor` / forensics).

use std::collections::BTreeMap;

use hc_core::Result;
use rusqlite::{Connection, OptionalExtension};

use crate::map_db_err;

pub fn get(conn: &Connection, key: &str) -> Result<Option<String>> {
    conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
        row.get(0)
    })
    .optional()
    .map_err(map_db_err)
}

pub fn put(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO settings(key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        rusqlite::params![key, value],
    )
    .map_err(map_db_err)?;
    Ok(())
}

pub fn remove(conn: &Connection, key: &str) -> Result<bool> {
    let removed = conn
        .execute("DELETE FROM settings WHERE key = ?1", [key])
        .map_err(map_db_err)?;
    Ok(removed > 0)
}

pub fn all(conn: &Connection) -> Result<BTreeMap<String, String>> {
    let mut stmt = conn
        .prepare("SELECT key, value FROM settings ORDER BY key ASC")
        .map_err(map_db_err)?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(map_db_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(map_db_err)?;
    Ok(rows.into_iter().collect())
}

/// Append an audit row (`audit_repo.write`).
pub fn audit(
    conn: &Connection,
    actor: Option<&str>,
    action: &str,
    target: Option<&str>,
    payload: Option<&str>,
) -> Result<()> {
    conn.execute(
        "INSERT INTO audit_log(ts, actor, action, target, payload) VALUES (?1, ?2, ?3, ?4, ?5)",
        rusqlite::params![hc_core::now_secs(), actor, action, target, payload],
    )
    .map_err(map_db_err)?;
    Ok(())
}

pub fn audit_count(conn: &Connection) -> Result<i64> {
    conn.query_row("SELECT COUNT(*) FROM audit_log", [], |row| row.get(0))
        .map_err(map_db_err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Db;

    #[test]
    fn settings_upsert_and_audit_append() {
        let db = Db::open_in_memory().expect("open");
        db.with(|conn| {
            // Seeded by 001_initial.sql.
            assert_eq!(
                get(conn, "active_stt_provider")?.as_deref(),
                Some("browser")
            );
            put(conn, "active_stt_provider", "openai")?;
            assert_eq!(get(conn, "active_stt_provider")?.as_deref(), Some("openai"));
            put(conn, "custom", "值")?;
            let all = all(conn)?;
            assert_eq!(all.get("custom").map(String::as_str), Some("值"));
            assert!(remove(conn, "custom")?);
            assert!(!remove(conn, "custom")?);
            audit(
                conn,
                Some("local-owner"),
                "search.source.update",
                Some("both"),
                None,
            )?;
            assert_eq!(audit_count(conn)?, 1);
            Ok(())
        })
        .expect("settings");
    }
}
