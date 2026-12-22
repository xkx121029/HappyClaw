//! `threads` / `thread_messages` repository (history read model).
//!
//! `thread_messages` is the dashboard projection introduced by migration 010; the
//! authoritative conversation state lives in the Python harness checkpoint, so a
//! row here is a *rendering* of a message, not the source of truth.

use hc_core::Result;
use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Value};

use crate::map_db_err;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadRow {
    pub id: i64,
    pub thread_id: String,
    pub agent_id: String,
    pub user_id: i64,
    pub channel_type: String,
    pub session_key: String,
    pub title: Option<String>,
    pub pinned: bool,
    pub last_active: i64,
    pub created_at: i64,
    pub conversation_mode: Option<String>,
    pub project_id: Option<String>,
    pub workspace_kind: Option<String>,
    pub workspace_dir: Option<String>,
}

const COLUMNS: &str =
    "id, thread_id, agent_id, user_id, channel_type, session_key, title, pinned, \
                       last_active, created_at, conversation_mode, project_id, workspace_kind, \
                       workspace_dir";

fn row_from(row: &rusqlite::Row<'_>) -> rusqlite::Result<ThreadRow> {
    Ok(ThreadRow {
        id: row.get(0)?,
        thread_id: row.get(1)?,
        agent_id: row.get(2)?,
        user_id: row.get(3)?,
        channel_type: row.get(4)?,
        session_key: row.get(5)?,
        title: row.get(6)?,
        pinned: row.get::<_, Option<i64>>(7)?.unwrap_or(0) != 0,
        last_active: row.get(8)?,
        created_at: row.get(9)?,
        conversation_mode: row.get(10)?,
        project_id: row.get(11)?,
        workspace_kind: row.get(12)?,
        workspace_dir: row.get(13)?,
    })
}

pub fn count(conn: &Connection) -> Result<i64> {
    conn.query_row("SELECT COUNT(*) FROM threads", [], |row| row.get(0))
        .map_err(map_db_err)
}

pub fn get(conn: &Connection, thread_id: &str) -> Result<Option<ThreadRow>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM threads WHERE thread_id = ?1"),
        [thread_id],
        |row| row_from(row),
    )
    .optional()
    .map_err(map_db_err)
}

/// Threads of one agent, newest activity first, optionally bounded by
/// `last_active < before` and `limit`.
pub fn list_for_agent(
    conn: &Connection,
    agent_id: &str,
    limit: u32,
    before: Option<i64>,
) -> Result<Vec<ThreadRow>> {
    let limit = limit.clamp(1, 200);
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {COLUMNS} FROM threads
             WHERE agent_id = ?1 AND (?2 IS NULL OR last_active < ?2)
             ORDER BY pinned DESC, last_active DESC
             LIMIT ?3"
        ))
        .map_err(map_db_err)?;
    let rows = stmt
        .query_map(rusqlite::params![agent_id, before, limit], |row| {
            row_from(row)
        })
        .map_err(map_db_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(map_db_err)?;
    Ok(rows)
}

/// Threads of one agent owned by `user_id`, newest activity first.
pub fn list_visible(
    conn: &Connection,
    agent_id: &str,
    user_id: i64,
    limit: u32,
) -> Result<Vec<ThreadRow>> {
    let limit = limit.clamp(1, 200);
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {COLUMNS} FROM threads
             WHERE agent_id = ?1 AND user_id = ?2
             ORDER BY pinned DESC, last_active DESC
             LIMIT ?3"
        ))
        .map_err(map_db_err)?;
    let rows = stmt
        .query_map(rusqlite::params![agent_id, user_id, limit], |row| {
            row_from(row)
        })
        .map_err(map_db_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(map_db_err)?;
    Ok(rows)
}

/// `thread_history_projection.status` — `pending`/`queued`/`running`/`ready`.
///
/// The Rust host only ever writes `ready` (it has no separate projection worker;
/// the sidecar protocol streams messages it can persist directly in M3).
pub fn projection_status(conn: &Connection, thread_id: &str) -> Result<String> {
    conn.query_row(
        "SELECT status FROM thread_history_projection WHERE thread_id = ?1",
        [thread_id],
        |row| row.get::<_, String>(0),
    )
    .optional()
    .map(|status| status.unwrap_or_else(|| "ready".to_string()))
    .map_err(map_db_err)
}

#[derive(Debug, Clone)]
pub struct NewThread<'a> {
    pub thread_id: &'a str,
    pub agent_id: &'a str,
    pub user_id: i64,
    pub channel_type: &'a str,
    pub session_key: &'a str,
    pub title: Option<&'a str>,
}

/// Insert a thread and its projection row (`INSERT OR IGNORE`, like migration 010).
pub fn create(conn: &Connection, new: &NewThread<'_>) -> Result<()> {
    let now = hc_core::now_secs();
    conn.execute(
        "INSERT INTO threads (thread_id, agent_id, user_id, channel_type, session_key, title,
                              pinned, last_active, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?7)",
        rusqlite::params![
            new.thread_id,
            new.agent_id,
            new.user_id,
            new.channel_type,
            new.session_key,
            new.title,
            now
        ],
    )
    .map_err(map_db_err)?;
    conn.execute(
        "INSERT OR IGNORE INTO thread_history_projection(thread_id, status, updated_at, error)
         VALUES (?1, 'ready', ?2, NULL)",
        rusqlite::params![new.thread_id, now],
    )
    .map_err(map_db_err)?;
    Ok(())
}

pub fn touch(conn: &Connection, thread_id: &str) -> Result<()> {
    conn.execute(
        "UPDATE threads SET last_active = ?1 WHERE thread_id = ?2",
        rusqlite::params![hc_core::now_secs(), thread_id],
    )
    .map_err(map_db_err)?;
    Ok(())
}

pub fn set_title(conn: &Connection, thread_id: &str, title: Option<&str>) -> Result<()> {
    conn.execute(
        "UPDATE threads SET title = ?1 WHERE thread_id = ?2",
        rusqlite::params![title, thread_id],
    )
    .map_err(map_db_err)?;
    Ok(())
}

pub fn set_pinned(conn: &Connection, thread_id: &str, pinned: bool) -> Result<()> {
    conn.execute(
        "UPDATE threads SET pinned = ?1 WHERE thread_id = ?2",
        rusqlite::params![i64::from(pinned), thread_id],
    )
    .map_err(map_db_err)?;
    Ok(())
}

pub fn delete(conn: &Connection, thread_id: &str) -> Result<bool> {
    let removed = conn
        .execute("DELETE FROM threads WHERE thread_id = ?1", [thread_id])
        .map_err(map_db_err)?;
    Ok(removed > 0)
}

/// Owner of a project row, used to reject another user's `project_id`.
///
/// Project metadata is only read here; the projects surface itself arrives with
/// the M5 knowledge/workspace work.
pub fn project_owner(conn: &Connection, project_id: &str) -> Result<Option<i64>> {
    conn.query_row(
        "SELECT user_id FROM projects WHERE project_id = ?1",
        [project_id],
        |row| row.get::<_, i64>(0),
    )
    .optional()
    .map_err(map_db_err)
}

/// Point a thread at a project workspace (mirrors `thread_repo.set_workspace`).
pub fn set_workspace(
    conn: &Connection,
    thread_id: &str,
    project_id: Option<&str>,
    workspace_kind: &str,
    workspace_dir: Option<&str>,
) -> Result<()> {
    conn.execute(
        "UPDATE threads SET project_id = ?1, workspace_kind = ?2, workspace_dir = ?3
         WHERE thread_id = ?4",
        rusqlite::params![project_id, workspace_kind, workspace_dir, thread_id],
    )
    .map_err(map_db_err)?;
    Ok(())
}

pub fn project(thread: &ThreadRow) -> Value {
    json!({
        "id": thread.id,
        "thread_id": thread.thread_id,
        "agent_id": thread.agent_id,
        "channel_type": thread.channel_type,
        "session_key": thread.session_key,
        "title": thread.title,
        "pinned": thread.pinned,
        "last_active": thread.last_active,
        "created_at": thread.created_at,
        "conversation_mode": thread.conversation_mode,
        "project_id": thread.project_id,
        "workspace_kind": thread.workspace_kind,
        "workspace_dir": thread.workspace_dir,
    })
}

#[derive(Debug, Clone)]
pub struct MessageRow {
    pub id: i64,
    pub thread_id: String,
    pub seq: i64,
    pub message_id: Option<String>,
    pub role: String,
    pub message_json: String,
    pub created_at: i64,
}

impl MessageRow {
    /// Message JSON as stored by the Python serializer, with the projection
    /// columns merged in so callers never see a bare string.
    pub fn to_json(&self) -> Value {
        let mut value: Value =
            serde_json::from_str(&self.message_json).unwrap_or_else(|_| json!({}));
        if let Some(object) = value.as_object_mut() {
            object.entry("seq").or_insert_with(|| json!(self.seq));
            object.entry("role").or_insert_with(|| json!(self.role));
            object
                .entry("created_at")
                .or_insert_with(|| json!(self.created_at));
            if let Some(message_id) = &self.message_id {
                object
                    .entry("message_id")
                    .or_insert_with(|| json!(message_id));
            }
        }
        value
    }
}

/// Next free `seq` for a thread (0 when empty).
pub fn next_seq(conn: &Connection, thread_id: &str) -> Result<i64> {
    let max: Option<i64> = conn
        .query_row(
            "SELECT MAX(seq) FROM thread_messages WHERE thread_id = ?1",
            [thread_id],
            |row| row.get(0),
        )
        .map_err(map_db_err)?;
    Ok(max.map_or(1, |value| value + 1))
}

/// Normalize a message payload into the shape both hosts can read.
///
/// `thread_messages.message_json` is the dashboard projection (migration 010)
/// shared by the Python host and this Rust host. Python reads it with LangChain
/// `messages_from_dict`, which requires a `{"type": ..., "data": {...}}` wire;
/// the Rust host and the dashboard consume `role`/`text`. A row written in only
/// one shape is invisible to the other side — e.g. a Rust-written chat is empty
/// after a rollback to Python (the "data parity" acceptance item).
///
/// If the payload already carries `type` (a LangChain wire), leave it untouched.
/// Otherwise augment the Rust `role`/`text` representation with the exact wire
/// LangChain expects, keeping the original fields so nothing loses data.
fn as_langchain_wire(message_json: &str, role: &str) -> String {
    let mut value: Value = serde_json::from_str(message_json).unwrap_or_else(|_| json!({}));
    let is_wire = value
        .as_object()
        .is_some_and(|object| object.contains_key("type"));
    if is_wire {
        return message_json.to_string();
    }
    let object = match value.as_object_mut() {
        Some(object) => object,
        None => return message_json.to_string(),
    };
    let text = object
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let lc_type = match role {
        "user" | "human" => "human",
        "assistant" | "ai" => "ai",
        "system" => "system",
        other => other,
    };
    let mut data = json!({
        "content": text,
        "additional_kwargs": {},
        "response_metadata": {},
        "type": lc_type,
        "name": Value::Null,
        "id": Value::Null,
    });
    // AIMessage carries these three extra keys in LangChain's wire format.
    if lc_type == "ai" {
        data["tool_calls"] = json!([]);
        data["invalid_tool_calls"] = json!([]);
        data["usage_metadata"] = Value::Null;
    }
    object.entry("type").or_insert_with(|| json!(lc_type));
    object.entry("data").or_insert_with(|| data);
    // Keep role/text for the Rust read model and the dashboard projection.
    object.entry("role").or_insert_with(|| json!(role));
    object.entry("text").or_insert_with(|| json!(text));
    value.to_string()
}

pub fn append_message(
    conn: &Connection,
    thread_id: &str,
    role: &str,
    message_json: &str,
    message_id: Option<&str>,
) -> Result<i64> {
    let seq = next_seq(conn, thread_id)?;
    let stored = as_langchain_wire(message_json, role);
    conn.execute(
        "INSERT INTO thread_messages (thread_id, seq, message_id, role, message_json, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        rusqlite::params![
            thread_id,
            seq,
            message_id,
            role,
            stored,
            hc_core::now_secs()
        ],
    )
    .map_err(map_db_err)?;
    touch(conn, thread_id)?;
    Ok(seq)
}

/// Messages newest-first, bounded by `limit` and `before_seq`.
pub fn list_messages(
    conn: &Connection,
    thread_id: &str,
    limit: u32,
    before_seq: Option<i64>,
) -> Result<Vec<MessageRow>> {
    let limit = limit.clamp(1, 500);
    let mut stmt = conn
        .prepare(
            "SELECT id, thread_id, seq, message_id, role, message_json, created_at
             FROM thread_messages
             WHERE thread_id = ?1 AND (?2 IS NULL OR seq < ?2)
             ORDER BY seq DESC LIMIT ?3",
        )
        .map_err(map_db_err)?;
    let rows = stmt
        .query_map(rusqlite::params![thread_id, before_seq, limit], |row| {
            Ok(MessageRow {
                id: row.get(0)?,
                thread_id: row.get(1)?,
                seq: row.get(2)?,
                message_id: row.get(3)?,
                role: row.get(4)?,
                message_json: row.get(5)?,
                created_at: row.get(6)?,
            })
        })
        .map_err(map_db_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(map_db_err)?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{agents, users, Db};

    #[test]
    fn rust_role_text_is_augmented_to_a_langchain_wire() {
        for (role, lc_type, extra) in [
            ("user", "human", false),
            ("assistant", "ai", true),
            ("system", "system", false),
        ] {
            let raw = json!({"role": role, "text": "你好"}).to_string();
            let out = as_langchain_wire(&raw, role);
            let v: Value = serde_json::from_str(&out).expect("valid json");
            assert_eq!(v["type"], json!(lc_type), "role {role}");
            assert_eq!(v["data"]["content"], json!("你好"), "role {role}");
            assert_eq!(v["data"]["type"], json!(lc_type), "role {role}");
            // Rust read model + dashboard keep their fields.
            assert_eq!(v["role"], json!(role));
            assert_eq!(v["text"], json!("你好"));
            if extra {
                assert_eq!(v["data"]["tool_calls"], json!([]));
                assert!(v["data"]["usage_metadata"].is_null());
            }
        }
    }

    #[test]
    fn existing_wire_is_not_rewritten() {
        let raw = r#"{"type":"ai","data":{"content":"原样"},"custom":1}"#;
        assert_eq!(as_langchain_wire(raw, "assistant"), raw);
    }

    #[test]
    fn append_message_stores_a_cross_host_compatible_payload() {
        let db = Db::open_in_memory().expect("open");
        let thread_id = seed(&db);
        db.with(|conn| {
            append_message(
                conn,
                &thread_id,
                "user",
                &json!({"role": "user", "text": "跨端"}).to_string(),
                None,
            )
        })
        .expect("append");
        let rows = db
            .with(|conn| list_messages(conn, &thread_id, 10, None))
            .expect("list");
        assert_eq!(rows.len(), 1);
        let stored: Value = serde_json::from_str(&rows[0].message_json).expect("json");
        assert_eq!(stored["type"], json!("human"));
        assert_eq!(stored["data"]["content"], json!("跨端"));
        assert_eq!(stored["text"], json!("跨端"));
    }

    fn seed(db: &Db) -> String {
        db.with(|conn| {
            let user_id =
                users::create(conn, "local-owner", "admin", Some("本机使用者"), "zh", "[]")?;
            agents::insert(conn, "agent-1", "A", None, None)?;
            create(
                conn,
                &NewThread {
                    thread_id: "thread-1",
                    agent_id: "agent-1",
                    user_id,
                    channel_type: "dashboard",
                    session_key: "dashboard:local",
                    title: Some("第一轮"),
                },
            )?;
            Ok("thread-1".to_string())
        })
        .expect("seed")
    }

    #[test]
    fn messages_keep_a_monotonic_seq_and_paginate() {
        let db = Db::open_in_memory().expect("open");
        let thread_id = seed(&db);
        db.with(|conn| {
            for index in 0..5 {
                append_message(
                    conn,
                    &thread_id,
                    "user",
                    &format!("{{\"text\":\"m{index}\"}}"),
                    None,
                )?;
            }
            let page = list_messages(conn, &thread_id, 2, None)?;
            assert_eq!(page.len(), 2);
            assert_eq!(page[0].seq, 5);
            let older = list_messages(conn, &thread_id, 10, Some(page[1].seq))?;
            assert_eq!(older.len(), 3);
            assert_eq!(older[0].seq, 3);
            assert_eq!(page[0].to_json()["text"], "m4");
            assert_eq!(next_seq(conn, &thread_id)?, 6);
            Ok(())
        })
        .expect("messages");
    }

    #[test]
    fn listing_orders_pinned_then_recent() {
        let db = Db::open_in_memory().expect("open");
        let thread_id = seed(&db);
        db.with(|conn| {
            set_pinned(conn, &thread_id, true)?;
            let rows = list_for_agent(conn, "agent-1", 10, None)?;
            assert_eq!(rows.len(), 1);
            assert!(rows[0].pinned);
            set_title(conn, &thread_id, Some("改名"))?;
            assert_eq!(
                get(conn, &thread_id)?.expect("thread").title.as_deref(),
                Some("改名")
            );
            assert!(delete(conn, &thread_id)?);
            assert_eq!(count(conn)?, 0);
            Ok(())
        })
        .expect("threads");
    }
}
