//! `infra/db/repos/knowledge.py` — the base rows and their JSON projection.
//!
//! Only the base-level statements are here. Document rows are written by the
//! Python sidecar (upload, OCR, chunking), so this module reads `doc_count` and
//! leaves the document table alone.
//!
//! The visibility projection keeps the group layer: a database inherited from a
//! multi-user install still has `resource_group_grant` rows, and `shared = 1`
//! with grants must read as `groups`, not `all`. The host has no group admin
//! surface, so those grants are never written here — they are only honoured on
//! read, exactly like `GroupAccess.visibility`.

use hc_core::{Error, Result};
use hc_db::users;
use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Map, Value};

use crate::gate::Settings;

/// `infra/knowledge/service.py` limits.
pub const MAX_DOCS_PER_KB: i64 = 100;
pub const MAX_BASES_PER_OWNER: i64 = 20;
pub const MAX_KB_MAX_DOCUMENTS: i64 = 10_000;

const RESOURCE_KNOWLEDGE_BASE: &str = "knowledge_base";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnowledgeBase {
    pub id: String,
    pub pk: i64,
    pub owner_user_id: i64,
    pub name: String,
    pub description: String,
    pub default_open: bool,
    pub shared: bool,
    pub icon_name: String,
    pub icon_url: String,
    pub embedding_model: String,
    pub embedding_dim: i64,
    pub doc_count: i64,
    pub max_documents: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

const COLUMNS: &str = "id, knowledge_base_id, owner_user_id, name, description, default_open, \
                       shared, icon_name, icon_url, embedding_model, embedding_dim, doc_count, \
                       max_documents, created_at, updated_at";

fn row_from(row: &rusqlite::Row<'_>) -> rusqlite::Result<KnowledgeBase> {
    Ok(KnowledgeBase {
        pk: row.get(0)?,
        id: row.get(1)?,
        owner_user_id: row.get(2)?,
        name: row.get(3)?,
        description: row.get(4)?,
        default_open: row.get::<_, i64>(5)? != 0,
        shared: row.get::<_, i64>(6)? != 0,
        icon_name: row.get(7)?,
        icon_url: row.get(8)?,
        embedding_model: row.get(9)?,
        embedding_dim: row.get(10)?,
        doc_count: row.get(11)?,
        max_documents: row.get(12)?,
        created_at: row.get(13)?,
        updated_at: row.get(14)?,
    })
}

fn map_db_err(err: rusqlite::Error) -> Error {
    Error::db(err.to_string())
}

/// `KnowledgeRepo.get_base`.
pub fn get_base(conn: &Connection, kb_id: &str) -> Result<Option<KnowledgeBase>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM knowledge_bases WHERE knowledge_base_id = ?1"),
        [kb_id],
        row_from,
    )
    .optional()
    .map_err(map_db_err)
}

/// `KnowledgeRepo.list_all` (admin / owner scope).
pub fn list_all(conn: &Connection) -> Result<Vec<KnowledgeBase>> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {COLUMNS} FROM knowledge_bases ORDER BY name"
        ))
        .map_err(map_db_err)?;
    let rows = stmt
        .query_map([], row_from)
        .map_err(map_db_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(map_db_err)?;
    Ok(rows)
}

/// `KnowledgeRepo.list_visible`: own bases, plus shared ones the actor may read.
///
/// The group clause is `NOT EXISTS(grants) OR actor is a member of a granted,
/// enabled group` — identical to `group_visibility_sql`.
pub fn list_visible(conn: &Connection, user_id: i64) -> Result<Vec<KnowledgeBase>> {
    let sql = format!(
        "SELECT {COLUMNS} FROM knowledge_bases kb
         WHERE (kb.owner_user_id = ?1 OR kb.shared = 1)
           AND (kb.owner_user_id = ?1 OR NOT EXISTS (
                  SELECT 1 FROM resource_group_grant g
                   WHERE g.resource_type = '{RESOURCE_KNOWLEDGE_BASE}'
                     AND g.resource_key = kb.knowledge_base_id)
                OR EXISTS (
                  SELECT 1 FROM resource_group_grant g
                    JOIN user_group_member m ON m.user_group_id = g.user_group_id
                    JOIN user_group ug ON ug.user_group_id = g.user_group_id AND ug.enabled = 1
                   WHERE g.resource_type = '{RESOURCE_KNOWLEDGE_BASE}'
                     AND g.resource_key = kb.knowledge_base_id
                     AND m.user_id = ?1))
         ORDER BY kb.name"
    );
    let mut stmt = conn.prepare(&sql).map_err(map_db_err)?;
    let rows = stmt
        .query_map([user_id], row_from)
        .map_err(map_db_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(map_db_err)?;
    Ok(rows)
}

pub fn count_bases_for_owner(conn: &Connection, owner_user_id: i64) -> Result<i64> {
    conn.query_row(
        "SELECT COUNT(*) FROM knowledge_bases WHERE owner_user_id = ?1",
        [owner_user_id],
        |row| row.get(0),
    )
    .map_err(map_db_err)
}

/// `KnowledgeRepo._allocate_base_id` — 6 Crockford base32 characters.
fn allocate_base_id(conn: &Connection) -> Result<String> {
    for _ in 0..16 {
        let candidate = hc_core::ids::new_short_id(6);
        if get_base(conn, &candidate)?.is_none() {
            return Ok(candidate);
        }
    }
    Err(Error::db("failed to allocate unique knowledge base id"))
}

#[derive(Debug, Clone)]
pub struct NewBase<'a> {
    pub owner_user_id: i64,
    pub name: &'a str,
    pub description: &'a str,
    pub default_open: bool,
    pub shared: bool,
    pub icon_name: &'a str,
    pub icon_url: &'a str,
    pub embedding_model: &'a str,
    pub max_documents: Option<i64>,
}

/// `KnowledgeRepo.create_base`.
pub fn create_base(conn: &Connection, new: &NewBase<'_>) -> Result<KnowledgeBase> {
    if let Some(limit) = new.max_documents {
        if limit < 0 || limit > MAX_KB_MAX_DOCUMENTS {
            return Err(Error::new(
                "KNOWLEDGE_BASE_LIMIT",
                format!("max_documents must be between 0 and {MAX_KB_MAX_DOCUMENTS}"),
            ));
        }
    }
    let owned = count_bases_for_owner(conn, new.owner_user_id)?;
    if owned >= MAX_BASES_PER_OWNER {
        return Err(Error::new(
            "KNOWLEDGE_BASE_LIMIT",
            format!("a user can own at most {MAX_BASES_PER_OWNER} knowledge bases"),
        ));
    }
    let kb_id = allocate_base_id(conn)?;
    let ts = hc_core::now_secs();
    let result = match new.max_documents {
        Some(limit) => conn.execute(
            "INSERT INTO knowledge_bases(knowledge_base_id, owner_user_id, name, description,
                    default_open, shared, icon_name, icon_url, embedding_model, embedding_dim,
                    doc_count, max_documents, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, 0, ?10, ?11, ?11)",
            rusqlite::params![
                kb_id,
                new.owner_user_id,
                new.name,
                new.description,
                i64::from(new.default_open),
                i64::from(new.shared),
                new.icon_name,
                new.icon_url,
                new.embedding_model,
                limit,
                ts
            ],
        ),
        None => conn.execute(
            "INSERT INTO knowledge_bases(knowledge_base_id, owner_user_id, name, description,
                    default_open, shared, icon_name, icon_url, embedding_model, embedding_dim,
                    doc_count, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, 0, ?10, ?10)",
            rusqlite::params![
                kb_id,
                new.owner_user_id,
                new.name,
                new.description,
                i64::from(new.default_open),
                i64::from(new.shared),
                new.icon_name,
                new.icon_url,
                new.embedding_model,
                ts
            ],
        ),
    };
    result.map_err(|err| {
        let text = err.to_string().to_ascii_lowercase();
        if text.contains("unique") || text.contains("duplicate") {
            Error::new(
                "KNOWLEDGE_NAME_TAKEN",
                format!("knowledge base name already exists: {}", new.name),
            )
        } else {
            Error::db(err.to_string())
        }
    })?;
    get_base(conn, &kb_id).and_then(|row| {
        row.ok_or_else(|| Error::db(format!("knowledge base insert failed: {kb_id}")))
    })
}

/// Partial update; the outer `Option` means "field provided".
#[derive(Debug, Default, Clone)]
pub struct UpdateBase {
    pub name: Option<String>,
    pub description: Option<String>,
    pub default_open: Option<bool>,
    pub shared: Option<bool>,
    pub icon_name: Option<String>,
    pub icon_url: Option<String>,
    pub max_documents: Option<i64>,
}

/// `KnowledgeRepo.update_base`.
pub fn update_base(conn: &Connection, kb_id: &str, patch: &UpdateBase) -> Result<()> {
    if let Some(limit) = patch.max_documents {
        if limit < 0 || limit > MAX_KB_MAX_DOCUMENTS {
            return Err(Error::new(
                "KNOWLEDGE_BASE_LIMIT",
                format!("max_documents must be between 0 and {MAX_KB_MAX_DOCUMENTS}"),
            ));
        }
    }
    let mut sets: Vec<&str> = Vec::new();
    let mut values: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
    macro_rules! set_text {
        ($field:expr, $column:literal) => {
            if let Some(value) = &$field {
                sets.push(concat!($column, " = ?"));
                values.push(Box::new(value.clone()));
            }
        };
    }
    set_text!(patch.name, "name");
    set_text!(patch.description, "description");
    set_text!(patch.icon_name, "icon_name");
    set_text!(patch.icon_url, "icon_url");
    if let Some(flag) = patch.default_open {
        sets.push("default_open = ?");
        values.push(Box::new(i64::from(flag)));
    }
    if let Some(flag) = patch.shared {
        sets.push("shared = ?");
        values.push(Box::new(i64::from(flag)));
    }
    if let Some(limit) = patch.max_documents {
        sets.push("max_documents = ?");
        values.push(Box::new(limit));
    }
    if sets.is_empty() {
        return Ok(());
    }
    sets.push("updated_at = ?");
    values.push(Box::new(hc_core::now_secs()));
    values.push(Box::new(kb_id.to_string()));
    let sql = format!(
        "UPDATE knowledge_bases SET {} WHERE knowledge_base_id = ?",
        sets.join(", ")
    );
    let params: Vec<&dyn rusqlite::ToSql> = values.iter().map(|value| value.as_ref()).collect();
    conn.execute(&sql, params.as_slice()).map_err(|err| {
        let text = err.to_string().to_ascii_lowercase();
        if text.contains("unique") || text.contains("duplicate") {
            Error::new("KNOWLEDGE_NAME_TAKEN", "knowledge base name already exists")
        } else {
            Error::db(err.to_string())
        }
    })?;
    Ok(())
}

/// `KnowledgeRepo.delete_base`; grants and blobs are cascaded/owned elsewhere.
pub fn delete_base(conn: &Connection, kb_id: &str) -> Result<bool> {
    conn.execute(
        &format!(
            "DELETE FROM resource_group_grant WHERE resource_type = '{RESOURCE_KNOWLEDGE_BASE}'
             AND resource_key = ?1"
        ),
        [kb_id],
    )
    .map_err(map_db_err)?;
    let removed = conn
        .execute(
            "DELETE FROM knowledge_bases WHERE knowledge_base_id = ?1",
            [kb_id],
        )
        .map_err(map_db_err)?;
    Ok(removed > 0)
}

/// `KnowledgeService.get_readable_base`: missing → `KNOWLEDGE_NOT_FOUND`,
/// present but not readable → `KNOWLEDGE_FORBIDDEN`.
pub fn require_readable(
    conn: &Connection,
    kb_id: &str,
    actor_user_id: i64,
) -> Result<KnowledgeBase> {
    let base = get_base(conn, kb_id)?.ok_or_else(|| {
        Error::new(
            "KNOWLEDGE_NOT_FOUND",
            format!("knowledge base {kb_id} not found"),
        )
    })?;
    if base.owner_user_id == actor_user_id {
        return Ok(base);
    }
    if base.shared && readable_through_groups(conn, kb_id, actor_user_id)? {
        return Ok(base);
    }
    Err(Error::new(
        "KNOWLEDGE_FORBIDDEN",
        "knowledge base read access is required",
    ))
}

/// `KnowledgeService.require_owner`.
pub fn require_owner(conn: &Connection, kb_id: &str, actor_user_id: i64) -> Result<KnowledgeBase> {
    let base = get_base(conn, kb_id)?.ok_or_else(|| {
        Error::new(
            "KNOWLEDGE_NOT_FOUND",
            format!("knowledge base {kb_id} not found"),
        )
    })?;
    if base.owner_user_id == actor_user_id {
        return Ok(base);
    }
    Err(Error::new(
        "KNOWLEDGE_FORBIDDEN",
        "knowledge base owner access is required",
    ))
}

fn readable_through_groups(conn: &Connection, kb_id: &str, user_id: i64) -> Result<bool> {
    let granted: Option<i64> = conn
        .query_row(
            &format!(
                "SELECT 1 FROM resource_group_grant WHERE resource_type = '{RESOURCE_KNOWLEDGE_BASE}'
                 AND resource_key = ?1"
            ),
            [kb_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(map_db_err)?;
    if granted.is_none() {
        // A shared base with no grants is visible to everyone.
        return Ok(true);
    }
    let member: Option<i64> = conn
        .query_row(
            &format!(
                "SELECT 1 FROM resource_group_grant g
                   JOIN user_group_member m ON m.user_group_id = g.user_group_id
                   JOIN user_group ug ON ug.user_group_id = g.user_group_id AND ug.enabled = 1
                  WHERE g.resource_type = '{RESOURCE_KNOWLEDGE_BASE}'
                    AND g.resource_key = ?1 AND m.user_id = ?2"
            ),
            rusqlite::params![kb_id, user_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(map_db_err)?;
    Ok(member.is_some())
}

fn grant_group_ids(conn: &Connection, kb_id: &str) -> Result<Vec<String>> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT user_group_id FROM resource_group_grant
                  WHERE resource_type = '{RESOURCE_KNOWLEDGE_BASE}' AND resource_key = ?1
                  ORDER BY user_group_id"
        ))
        .map_err(map_db_err)?;
    let rows = stmt
        .query_map([kb_id], |row| row.get::<_, String>(0))
        .map_err(map_db_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(map_db_err)?;
    Ok(rows)
}

/// `router/base_payload`: the row, plus `knowledge_base_id`, the display icon,
/// the visibility pair and the owner's names.
pub fn base_payload(conn: &Connection, base: &KnowledgeBase) -> Result<Value> {
    let mut payload = Map::new();
    payload.insert("id".into(), json!(base.id));
    payload.insert("pk".into(), json!(base.pk));
    payload.insert("owner_user_id".into(), json!(base.owner_user_id));
    payload.insert("name".into(), json!(base.name));
    payload.insert("description".into(), json!(base.description));
    payload.insert("default_open".into(), json!(base.default_open));
    payload.insert("shared".into(), json!(base.shared));
    payload.insert("icon_name".into(), json!(base.icon_name));
    payload.insert("icon_url".into(), json!(base.icon_url));
    payload.insert("embedding_model".into(), json!(base.embedding_model));
    payload.insert("embedding_dim".into(), json!(base.embedding_dim));
    payload.insert("doc_count".into(), json!(base.doc_count));
    payload.insert("max_documents".into(), json!(base.max_documents));
    payload.insert("created_at".into(), json!(base.created_at));
    payload.insert("updated_at".into(), json!(base.updated_at));
    payload.insert("knowledge_base_id".into(), json!(base.id));

    let group_ids = grant_group_ids(conn, &base.id)?;
    let visibility = if !base.shared {
        "owner"
    } else if group_ids.is_empty() {
        "all"
    } else {
        "groups"
    };
    payload.insert("visibility".into(), json!(visibility));
    payload.insert("group_ids".into(), json!(group_ids));

    match users::get(conn, base.owner_user_id)? {
        Some(owner) => {
            payload.insert("owner_username".into(), json!(owner.username));
            payload.insert(
                "owner_display_name".into(),
                json!(owner.display_name.unwrap_or_else(|| owner.username.clone())),
            );
        }
        None => {
            payload.insert("owner_username".into(), Value::Null);
            payload.insert("owner_display_name".into(), Value::Null);
        }
    }
    Ok(Value::Object(payload))
}

/// `knowledge_bases_enabled` and friends, read once per request.
pub fn read_settings(conn: &Connection) -> Result<Settings> {
    let mut stmt = conn
        .prepare("SELECT key, value FROM settings")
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

#[cfg(test)]
mod tests {
    use super::*;
    use hc_db::Db;

    fn seed_user(db: &Db) -> i64 {
        db.with(|conn| users::create(conn, "owner", "admin", Some("Owner"), "zh", "[]"))
            .expect("user")
    }

    fn new_base<'a>(owner: i64) -> NewBase<'a> {
        NewBase {
            owner_user_id: owner,
            name: "资料库",
            description: "",
            default_open: false,
            shared: false,
            icon_name: "",
            icon_url: "",
            embedding_model: "BAAI/bge-small-zh-v1.5",
            max_documents: None,
        }
    }

    #[test]
    fn create_list_update_delete_roundtrip() {
        let db = Db::open_in_memory().expect("open");
        let owner = seed_user(&db);
        db.with(|conn| {
            let base = create_base(conn, &new_base(owner))?;
            assert_eq!(base.id.len(), 6);
            assert_eq!(base.max_documents, 100, "column default");
            assert_eq!(count_bases_for_owner(conn, owner)?, 1);

            let payload = base_payload(conn, &base)?;
            assert_eq!(payload["knowledge_base_id"], json!(base.id));
            assert_eq!(payload["visibility"], json!("owner"));
            assert_eq!(payload["group_ids"], json!([]));
            assert_eq!(payload["owner_username"], json!("owner"));
            assert_eq!(payload["owner_display_name"], json!("Owner"));

            let visible = list_visible(conn, owner)?;
            assert_eq!(visible.len(), 1);

            update_base(
                conn,
                &base.id,
                &UpdateBase {
                    name: Some("改名".into()),
                    shared: Some(true),
                    ..UpdateBase::default()
                },
            )?;
            let updated = get_base(conn, &base.id)?.expect("row");
            assert_eq!(updated.name, "改名");
            let payload = base_payload(conn, &updated)?;
            assert_eq!(payload["visibility"], json!("all"));

            assert!(delete_base(conn, &base.id)?);
            assert!(get_base(conn, &base.id)?.is_none());
            Ok(())
        })
        .expect("crud");
    }

    #[test]
    fn duplicate_names_and_limits_are_rejected() {
        let db = Db::open_in_memory().expect("open");
        let owner = seed_user(&db);
        db.with(|conn| {
            create_base(conn, &new_base(owner))?;
            let err = create_base(conn, &new_base(owner)).expect_err("duplicate");
            assert_eq!(err.code(), "KNOWLEDGE_NAME_TAKEN");
            let err = create_base(
                conn,
                &NewBase {
                    name: "超大",
                    max_documents: Some(MAX_KB_MAX_DOCUMENTS + 1),
                    ..new_base(owner)
                },
            )
            .expect_err("limit");
            assert_eq!(err.code(), "KNOWLEDGE_BASE_LIMIT");
            Ok(())
        })
        .expect("limits");
    }

    #[test]
    fn readable_requires_owner_or_shared() {
        let db = Db::open_in_memory().expect("open");
        let owner = seed_user(&db);
        let other = db
            .with(|conn| users::create(conn, "guest", "user", None, "zh", "[]"))
            .expect("guest");
        db.with(|conn| {
            let base = create_base(conn, &new_base(owner))?;
            let err = require_readable(conn, &base.id, other).expect_err("forbidden");
            assert_eq!(err.code(), "KNOWLEDGE_FORBIDDEN");
            update_base(
                conn,
                &base.id,
                &UpdateBase {
                    shared: Some(true),
                    ..UpdateBase::default()
                },
            )?;
            assert!(require_readable(conn, &base.id, other).is_ok());
            let missing = require_readable(conn, "ZZZZZZ", owner).expect_err("missing");
            assert_eq!(missing.code(), "KNOWLEDGE_NOT_FOUND");
            Ok(())
        })
        .expect("access");
    }
}
