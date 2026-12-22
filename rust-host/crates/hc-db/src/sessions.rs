//! `sessions` repository — session key → thread binding plus unread counts.
//!
//! A session key is `"{agent_id}:{channel_type}:{channel_subject_id}:{chat_type}"`
//! (`ThreadRegistry.make_key`); the dashboard uses
//! `"{agent_id}:dashboard:{user_id}:dm"`. `sessions.thread_id` is the *active*
//! thread for that key, which is how "new chat" keeps working without creating a
//! thread row per keystroke.

use hc_core::Result;
use rusqlite::{Connection, OptionalExtension};

use crate::map_db_err;

pub const CHANNEL_DASHBOARD: &str = "dashboard";
pub const CHAT_TYPE_DM: &str = "dm";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionRow {
    pub session_key: String,
    pub agent_id: String,
    pub user_id: i64,
    pub channel_type: String,
    pub chat_type: String,
    pub thread_id: String,
    pub unread_count: i64,
    pub updated_at: i64,
}

/// `ThreadRegistry.make_key`.
pub fn key(agent_id: &str, channel_type: &str, subject_id: &str, chat_type: &str) -> String {
    format!("{agent_id}:{channel_type}:{subject_id}:{chat_type}")
}

/// `ThreadRegistry.dashboard_key`.
pub fn dashboard_key(agent_id: &str, user_id: i64) -> String {
    key(
        agent_id,
        CHANNEL_DASHBOARD,
        &user_id.to_string(),
        CHAT_TYPE_DM,
    )
}

pub fn get(conn: &Connection, session_key: &str) -> Result<Option<SessionRow>> {
    conn.query_row(
        "SELECT session_key, agent_id, user_id, channel_type, chat_type, thread_id,
                unread_count, updated_at
         FROM sessions WHERE session_key = ?1",
        [session_key],
        |row| {
            Ok(SessionRow {
                session_key: row.get(0)?,
                agent_id: row.get(1)?,
                user_id: row.get(2)?,
                channel_type: row.get(3)?,
                chat_type: row.get(4)?,
                thread_id: row.get(5)?,
                unread_count: row.get(6)?,
                updated_at: row.get(7)?,
            })
        },
    )
    .optional()
    .map_err(map_db_err)
}

/// Bind (or rebind) a session key to a thread.
pub fn bind(
    conn: &Connection,
    session_key: &str,
    agent_id: &str,
    user_id: i64,
    channel_type: &str,
    chat_type: &str,
    thread_id: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO sessions(session_key, agent_id, user_id, channel_type, chat_type,
                              thread_id, updated_at, unread_count)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0)
         ON CONFLICT(session_key) DO UPDATE SET
           thread_id = excluded.thread_id,
           updated_at = excluded.updated_at",
        rusqlite::params![
            session_key,
            agent_id,
            user_id,
            channel_type,
            chat_type,
            thread_id,
            hc_core::now_secs()
        ],
    )
    .map_err(map_db_err)?;
    Ok(())
}

/// `session_repo.mark_unread` — bump the counter used by the sidebar badge.
pub fn mark_unread(conn: &Connection, session_key: &str) -> Result<()> {
    conn.execute(
        "UPDATE sessions SET unread_count = unread_count + 1, updated_at = ?1
         WHERE session_key = ?2",
        rusqlite::params![hc_core::now_secs(), session_key],
    )
    .map_err(map_db_err)?;
    Ok(())
}

pub fn clear_unread(conn: &Connection, session_key: &str) -> Result<()> {
    conn.execute(
        "UPDATE sessions SET unread_count = 0, updated_at = ?1 WHERE session_key = ?2",
        rusqlite::params![hc_core::now_secs(), session_key],
    )
    .map_err(map_db_err)?;
    Ok(())
}

/// Unread totals per agent for one user (the dashboard sidebar).
pub fn unread_totals_by_agent(
    conn: &Connection,
    user_id: i64,
) -> Result<std::collections::BTreeMap<String, i64>> {
    let mut stmt = conn
        .prepare(
            "SELECT agent_id, COALESCE(SUM(unread_count), 0) FROM sessions
             WHERE user_id = ?1 GROUP BY agent_id",
        )
        .map_err(map_db_err)?;
    let rows = stmt
        .query_map([user_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })
        .map_err(map_db_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(map_db_err)?;
    Ok(rows.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{agents, users, Db};

    #[test]
    fn keys_match_the_python_format() {
        assert_eq!(dashboard_key("a1", 7), "a1:dashboard:7:dm");
        assert_eq!(key("a1", "feishu", "ou_x", "group"), "a1:feishu:ou_x:group");
    }

    #[test]
    fn binding_is_upserted_and_unread_is_per_agent() {
        let db = Db::open_in_memory().expect("open");
        db.with(|conn| {
            let user_id = users::create(conn, "u", "admin", None, "zh", "[]")?;
            agents::insert(conn, "a1", "A", None, None)?;
            let session_key = dashboard_key("a1", user_id);
            assert!(get(conn, &session_key)?.is_none());
            bind(
                conn,
                &session_key,
                "a1",
                user_id,
                CHANNEL_DASHBOARD,
                CHAT_TYPE_DM,
                "t1",
            )?;
            bind(
                conn,
                &session_key,
                "a1",
                user_id,
                CHANNEL_DASHBOARD,
                CHAT_TYPE_DM,
                "t2",
            )?;
            let row = get(conn, &session_key)?.expect("session");
            assert_eq!(row.thread_id, "t2");
            mark_unread(conn, &session_key)?;
            mark_unread(conn, &session_key)?;
            let totals = unread_totals_by_agent(conn, user_id)?;
            assert_eq!(totals.get("a1").copied(), Some(2));
            clear_unread(conn, &session_key)?;
            let totals = unread_totals_by_agent(conn, user_id)?;
            assert_eq!(totals.get("a1").copied(), Some(0));
            Ok(())
        })
        .expect("sessions");
    }
}
