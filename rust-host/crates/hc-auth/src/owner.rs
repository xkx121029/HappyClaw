//! Local owner resolution and the `/api/auth/me` projection.
//!
//! Resolution order (`infra/users/owner.py`):
//! 1. the `local_owner` marker row, when it points at an active user;
//! 2. otherwise the lowest-id active admin;
//! 3. otherwise the lowest-id active user;
//! 4. otherwise create `local-owner` (no password, role `admin`).
//!
//! No row is ever deleted or rewritten, so old multi-account data survives.

use hc_core::{Error, Result};
use hc_db::{users, Db};

/// Role reported to the dashboard for the local owner (`auth.py::LOCAL_ROLE`).
pub const LOCAL_ROLE: &str = "local";
pub const OWNER_DISPLAY_NAME: &str = "本机使用者";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalOwner {
    pub id: i64,
    pub username: String,
    pub display_name: String,
    pub locale: String,
}

impl LocalOwner {
    /// `role` is always `local`: the dashboard only needs to know this is the
    /// one local account, not the database role used for adoption.
    pub fn role(&self) -> &'static str {
        LOCAL_ROLE
    }
}

/// Resolve (and, on an empty installation, create) the local owner.
pub fn resolve_owner(db: &Db) -> Result<LocalOwner> {
    let resolved = db.transaction(|conn| {
        if let Some(id) = users::recorded_owner_id(conn)? {
            if let Some(row) = users::get(conn, id)? {
                if !row.disabled {
                    return Ok((id, "marker"));
                }
            }
            tracing::warn!(
                user_id = id,
                "local_owner points at a missing/disabled user; re-adopting"
            );
        }
        let id = match users::first_active_user_id(conn)? {
            Some(id) => id,
            None => {
                let permissions =
                    serde_json::to_string(&crate::permissions::all_sorted()).unwrap_or_default();
                let id = users::create(
                    conn,
                    users::OWNER_USERNAME,
                    "admin",
                    Some(users::OWNER_DISPLAY_NAME),
                    "zh",
                    &permissions,
                )?;
                tracing::info!(user_id = id, "created local owner");
                id
            }
        };
        users::record_owner(conn, id, "adopted")?;
        Ok((id, "adopted"))
    })?;

    let row = db
        .with(|conn| users::get(conn, resolved.0))?
        .ok_or_else(|| {
            Error::new(
                "SINGLE_USER_INIT_FAILED",
                "local owner vanished right after resolution",
            )
        })?;
    Ok(LocalOwner {
        id: row.id,
        display_name: row
            .display_name
            .clone()
            .unwrap_or_else(|| fallback_display_name(&row.username)),
        username: row.username,
        locale: row.locale,
    })
}

fn fallback_display_name(username: &str) -> String {
    if username == users::OWNER_USERNAME {
        OWNER_DISPLAY_NAME.to_string()
    } else {
        username.to_string()
    }
}

/// `auth.py::me_payload` — the JSON every client caches as "who am I".
pub fn me_payload(db: &Db, owner: &LocalOwner) -> Result<serde_json::Value> {
    let (avatar_icon, avatar_url) = db.with(|conn| {
        let row = users::get(conn, owner.id)?;
        let icon = row.and_then(|row| row.avatar_icon);
        let url = hc_db::avatars::url(
            conn,
            hc_db::avatars::KIND_USER,
            &owner.id.to_string(),
            &format!("/api/users/{}/avatar", owner.id),
        )?;
        Ok((icon, url))
    })?;
    Ok(serde_json::json!({
        "id": owner.id,
        "username": owner.username,
        "role": owner.role(),
        "display_name": owner.display_name,
        "locale": normalize_locale(&owner.locale),
        "is_local_owner": true,
        "avatar_icon": avatar_icon,
        "avatar_url": avatar_url,
    }))
}

/// `utils/locale.py::normalize_locale`: anything starting with `zh` is Chinese,
/// everything else is English.
pub fn normalize_locale(raw: &str) -> &'static str {
    if raw
        .trim()
        .to_lowercase()
        .replace('_', "-")
        .starts_with("zh")
    {
        "zh"
    } else {
        "en"
    }
}

/// `utils/locale.py::resolve_request_locale` from an `Accept-Language` value.
pub fn resolve_locale_from_header(raw: Option<&str>) -> &'static str {
    match raw {
        Some(value) if !value.trim().is_empty() => {
            let first = value.split(',').next().unwrap_or("").trim();
            let tag = first.split(';').next().unwrap_or("").trim();
            normalize_locale(tag)
        }
        _ => "zh",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_an_owner_on_an_empty_installation() {
        let db = Db::open_in_memory().expect("open");
        let owner = resolve_owner(&db).expect("resolve");
        assert_eq!(owner.username, users::OWNER_USERNAME);
        assert_eq!(owner.role(), "local");
        assert_eq!(owner.display_name, OWNER_DISPLAY_NAME);
        // Second resolution reuses the same row instead of creating another.
        let again = resolve_owner(&db).expect("resolve twice");
        assert_eq!(again.id, owner.id);
        assert_eq!(db.count_users().expect("count"), 1);
        let payload = me_payload(&db, &owner).expect("payload");
        assert_eq!(payload["id"], owner.id);
        assert_eq!(payload["role"], "local");
        assert_eq!(payload["is_local_owner"], true);
        assert_eq!(payload["locale"], "zh");
    }

    #[test]
    fn adopts_an_existing_admin_instead_of_creating_one() {
        let db = Db::open_in_memory().expect("open");
        let existing = db
            .with(|conn| users::create(conn, "alice", "admin", Some("Alice"), "en", "[]"))
            .expect("create");
        let owner = resolve_owner(&db).expect("resolve");
        assert_eq!(owner.id, existing);
        assert_eq!(owner.username, "alice");
        assert_eq!(owner.locale, "en");
        assert_eq!(db.count_users().expect("count"), 1);
    }

    #[test]
    fn locale_normalization_matches_python() {
        assert_eq!(normalize_locale("zh-CN"), "zh");
        assert_eq!(normalize_locale("zh_TW"), "zh");
        assert_eq!(normalize_locale("en-US"), "en");
        assert_eq!(normalize_locale("fr"), "en");
        assert_eq!(resolve_locale_from_header(Some("en-US,en;q=0.9")), "en");
        assert_eq!(resolve_locale_from_header(Some("zh-CN,zh;q=0.9")), "zh");
        assert_eq!(resolve_locale_from_header(None), "zh");
        assert_eq!(resolve_locale_from_header(Some("")), "zh");
    }
}
