//! `users` / `local_owner` repository.
//!
//! Single-user mode has no credentials; the row exists so every legacy
//! `user_id` column and foreign key stays valid. Resolution order is copied from
//! `infra/users/owner.py`: `local_owner` marker → lowest active admin → lowest
//! active user → create `local-owner`.

use hc_core::Result;
use rusqlite::{Connection, OptionalExtension};

use crate::map_db_err;

/// Username created on an empty installation (`owner.py::OWNER_USERNAME`).
pub const OWNER_USERNAME: &str = "local-owner";
/// Display name created on an empty installation (`owner.py`).
pub const OWNER_DISPLAY_NAME: &str = "本机使用者";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserRow {
    pub id: i64,
    pub username: String,
    pub role: String,
    pub display_name: Option<String>,
    pub locale: String,
    pub disabled: bool,
    pub permissions: String,
    pub email: Option<String>,
    pub avatar_icon: Option<String>,
    pub created_at: i64,
}

const SELECT: &str = "SELECT id, username, role, display_name, locale, disabled, permissions, \
                      email, avatar_icon, created_at FROM users";

fn row_from(row: &rusqlite::Row<'_>) -> rusqlite::Result<UserRow> {
    Ok(UserRow {
        id: row.get(0)?,
        username: row.get(1)?,
        role: row.get(2)?,
        display_name: row.get(3)?,
        locale: row
            .get::<_, Option<String>>(4)?
            .unwrap_or_else(|| "zh".to_string()),
        disabled: row.get::<_, Option<i64>>(5)?.unwrap_or(0) != 0,
        permissions: row
            .get::<_, Option<String>>(6)?
            .unwrap_or_else(|| "[]".to_string()),
        email: row.get(7)?,
        avatar_icon: row.get(8)?,
        created_at: row.get::<_, Option<i64>>(9)?.unwrap_or(0),
    })
}

pub fn count(conn: &Connection) -> Result<i64> {
    conn.query_row("SELECT COUNT(*) FROM users", [], |row| row.get(0))
        .map_err(map_db_err)
}

pub fn list(conn: &Connection) -> Result<Vec<UserRow>> {
    let mut stmt = conn
        .prepare(&format!("{SELECT} ORDER BY id ASC"))
        .map_err(map_db_err)?;
    let rows = stmt
        .query_map([], |row| row_from(row))
        .map_err(map_db_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(map_db_err)?;
    Ok(rows)
}

pub fn get(conn: &Connection, id: i64) -> Result<Option<UserRow>> {
    conn.query_row(&format!("{SELECT} WHERE id = ?1"), [id], |row| {
        row_from(row)
    })
    .optional()
    .map_err(map_db_err)
}

pub fn get_by_username(conn: &Connection, username: &str) -> Result<Option<UserRow>> {
    conn.query_row(
        &format!("{SELECT} WHERE username = ?1"),
        [username],
        |row| row_from(row),
    )
    .optional()
    .map_err(map_db_err)
}

/// Create a user row. `password_hash` stays NULL: single-user mode never checks
/// a password (migration 007 made the column nullable for exactly this).
pub fn create(
    conn: &Connection,
    username: &str,
    role: &str,
    display_name: Option<&str>,
    locale: &str,
    permissions: &str,
) -> Result<i64> {
    conn.execute(
        "INSERT INTO users (username, password_hash, role, display_name, locale,
                            permissions, created_at)
         VALUES (?1, NULL, ?2, ?3, ?4, ?5, ?6)",
        rusqlite::params![
            username,
            role,
            display_name,
            locale,
            permissions,
            hc_core::now_secs()
        ],
    )
    .map_err(map_db_err)?;
    Ok(conn.last_insert_rowid())
}

pub fn set_display_name(conn: &Connection, id: i64, value: Option<&str>) -> Result<()> {
    conn.execute(
        "UPDATE users SET display_name = ?1 WHERE id = ?2",
        rusqlite::params![value, id],
    )
    .map_err(map_db_err)?;
    Ok(())
}

pub fn set_locale(conn: &Connection, id: i64, value: Option<&str>) -> Result<()> {
    conn.execute(
        "UPDATE users SET locale = ?1 WHERE id = ?2",
        rusqlite::params![value.unwrap_or("zh"), id],
    )
    .map_err(map_db_err)?;
    Ok(())
}

pub fn set_avatar_icon(conn: &Connection, id: i64, value: Option<&str>) -> Result<()> {
    conn.execute(
        "UPDATE users SET avatar_icon = ?1 WHERE id = ?2",
        rusqlite::params![value, id],
    )
    .map_err(map_db_err)?;
    Ok(())
}

/// `local_owner.user_id`, when the marker row exists.
pub fn recorded_owner_id(conn: &Connection) -> Result<Option<i64>> {
    conn.query_row(
        "SELECT user_id FROM local_owner ORDER BY adopted_at ASC, user_id ASC LIMIT 1",
        [],
        |row| row.get::<_, i64>(0),
    )
    .optional()
    .map_err(map_db_err)
}

pub fn record_owner(conn: &Connection, user_id: i64, source: &str) -> Result<()> {
    let existing = recorded_owner_id(conn)?;
    match existing {
        Some(id) if id == user_id => Ok(()),
        Some(_) => conn
            .execute(
                "UPDATE local_owner SET user_id = ?1, adopted_at = ?2, source = ?3",
                rusqlite::params![user_id, hc_core::now_secs(), source],
            )
            .map(|_| ())
            .map_err(map_db_err),
        None => conn
            .execute(
                "INSERT INTO local_owner(user_id, adopted_at, source) VALUES (?1, ?2, ?3)",
                rusqlite::params![user_id, hc_core::now_secs(), source],
            )
            .map(|_| ())
            .map_err(map_db_err),
    }
}

/// Lowest-id active admin, else lowest-id active user (`owner.py::_first_active_user`).
pub fn first_active_user_id(conn: &Connection) -> Result<Option<i64>> {
    let admin: Option<i64> = conn
        .query_row(
            "SELECT id FROM users WHERE role = 'admin' AND disabled = 0 ORDER BY id LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(map_db_err)?;
    if admin.is_some() {
        return Ok(admin);
    }
    conn.query_row(
        "SELECT id FROM users WHERE disabled = 0 ORDER BY id LIMIT 1",
        [],
        |row| row.get(0),
    )
    .optional()
    .map_err(map_db_err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Db;

    #[test]
    fn owner_resolution_creates_then_reuses_the_account() {
        let db = Db::open_in_memory().expect("open");
        db.with(|conn| {
            assert_eq!(count(conn)?, 0);
            assert_eq!(recorded_owner_id(conn)?, None);
            assert_eq!(first_active_user_id(conn)?, None);
            let id = create(
                conn,
                OWNER_USERNAME,
                "admin",
                Some(OWNER_DISPLAY_NAME),
                "zh",
                "[]",
            )?;
            record_owner(conn, id, "adopted")?;
            let row = get(conn, id)?.expect("row");
            assert_eq!(row.username, OWNER_USERNAME);
            assert!(!row.disabled);
            assert_eq!(recorded_owner_id(conn)?, Some(id));
            // Re-recording the same owner is a no-op; a different one updates.
            record_owner(conn, id, "adopted")?;
            assert_eq!(recorded_owner_id(conn)?, Some(id));
            Ok(())
        })
        .expect("owner");
    }

    #[test]
    fn profile_updates_are_persisted() {
        let db = Db::open_in_memory().expect("open");
        db.with(|conn| {
            let id = create(conn, "u1", "admin", None, "zh", "[]")?;
            set_display_name(conn, id, Some("名字"))?;
            set_locale(conn, id, Some("en"))?;
            set_avatar_icon(conn, id, Some("cat"))?;
            let row = get(conn, id)?.expect("row");
            assert_eq!(row.display_name.as_deref(), Some("名字"));
            assert_eq!(row.locale, "en");
            assert_eq!(row.avatar_icon.as_deref(), Some("cat"));
            Ok(())
        })
        .expect("profile");
    }
}
