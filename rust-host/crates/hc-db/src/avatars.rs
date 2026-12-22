//! `profile_avatars` repository (bytes live in SQLite, keyed by owner kind/id).
//!
//! Mirrors `infra/db/repos/profile_avatars.py` + `infra/users/profile_avatar.py`:
//! the media type is sniffed from the payload, never taken from the request.

use hc_core::Result;
use rusqlite::{Connection, OptionalExtension};

use crate::map_db_err;

pub const KIND_USER: &str = "user";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Avatar {
    pub media_type: String,
    pub content: Vec<u8>,
    pub updated_at: i64,
}

/// Sniff an image type from magic bytes.
///
/// Supports the formats the dashboard can render as a portrait: PNG, JPEG, GIF,
/// WEBP. Anything else is rejected (Python raises `AVATAR_INVALID`).
pub fn sniff_media_type(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        return Some("image/png");
    }
    if data.starts_with(&[0xff, 0xd8, 0xff]) {
        return Some("image/jpeg");
    }
    if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        return Some("image/gif");
    }
    if data.len() > 12 && data.starts_with(b"RIFF") && &data[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    None
}

pub fn get(conn: &Connection, kind: &str, key: &str) -> Result<Option<Avatar>> {
    conn.query_row(
        "SELECT media_type, content, updated_at FROM profile_avatars
         WHERE owner_kind = ?1 AND owner_id = ?2",
        rusqlite::params![kind, key],
        |row| {
            Ok(Avatar {
                media_type: row.get(0)?,
                content: row.get(1)?,
                updated_at: row.get(2)?,
            })
        },
    )
    .optional()
    .map_err(map_db_err)
}

pub fn put(conn: &Connection, kind: &str, key: &str, data: &[u8], media_type: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO profile_avatars(owner_kind, owner_id, media_type, content, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(owner_kind, owner_id) DO UPDATE SET
           media_type = excluded.media_type,
           content = excluded.content,
           updated_at = excluded.updated_at",
        rusqlite::params![kind, key, media_type, data, hc_core::now_secs()],
    )
    .map_err(map_db_err)?;
    Ok(())
}

pub fn delete(conn: &Connection, kind: &str, key: &str) -> Result<bool> {
    let removed = conn
        .execute(
            "DELETE FROM profile_avatars WHERE owner_kind = ?1 AND owner_id = ?2",
            rusqlite::params![kind, key],
        )
        .map_err(map_db_err)?;
    Ok(removed > 0)
}

/// `profile_avatar_url(...)`: `None` when nothing is stored.
pub fn url(conn: &Connection, kind: &str, key: &str, api_path: &str) -> Result<Option<String>> {
    Ok(get(conn, kind, key)?.map(|avatar| format!("{api_path}?v={}", avatar.updated_at)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Db;

    const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0];

    #[test]
    fn stores_and_replaces_one_portrait_per_owner() {
        let db = Db::open_in_memory().expect("open");
        db.with(|conn| {
            assert!(get(conn, KIND_USER, "1")?.is_none());
            put(conn, KIND_USER, "1", PNG, "image/png")?;
            let stored = get(conn, KIND_USER, "1")?.expect("avatar");
            assert_eq!(stored.media_type, "image/png");
            assert_eq!(stored.content, PNG);
            assert!(url(conn, KIND_USER, "1", "/api/users/1/avatar")?.is_some());
            put(conn, KIND_USER, "1", PNG, "image/png")?;
            assert!(delete(conn, KIND_USER, "1")?);
            assert!(get(conn, KIND_USER, "1")?.is_none());
            Ok(())
        })
        .expect("avatars");
    }

    #[test]
    fn sniffs_supported_formats_only() {
        assert_eq!(sniff_media_type(PNG), Some("image/png"));
        assert_eq!(sniff_media_type(&[0xff, 0xd8, 0xff, 0]), Some("image/jpeg"));
        assert_eq!(sniff_media_type(b"GIF89a.."), Some("image/gif"));
        assert_eq!(
            sniff_media_type(b"RIFF\0\0\0\0WEBPVP8 "),
            Some("image/webp")
        );
        assert_eq!(sniff_media_type(b"%PDF-1.7"), None);
    }
}
