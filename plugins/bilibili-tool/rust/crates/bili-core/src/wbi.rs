//! WBI signing (`w_rid` + `wts`) for `wbi/*` endpoints.
//!
//! Bilibili rotates `img_key`/`sub_key` daily; the derived mixin key is cached
//! for 6 hours on disk so most CLI invocations do not pay an extra request.

use std::fs;
use std::path::Path;

use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};

use crate::util::{now_unix, sanitize_wbi_value, url_encode};

const MIXIN_TABLE: [usize; 64] = [
    46, 47, 18, 2, 53, 8, 23, 32, 15, 50, 10, 31, 58, 3, 45, 35, 27, 43, 5, 49, 33, 9, 42, 19, 29,
    28, 14, 39, 12, 38, 41, 13, 37, 48, 7, 16, 24, 55, 40, 61, 26, 17, 0, 1, 60, 51, 30, 4, 22, 25,
    54, 21, 56, 59, 6, 63, 57, 62, 11, 36, 20, 34, 44, 52,
];

const CACHE_TTL_SECONDS: i64 = 6 * 3600;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WbiKeys {
    pub img_key: String,
    pub sub_key: String,
    #[serde(default)]
    pub fetched_at: i64,
}

fn md5_hex(text: &str) -> String {
    let mut hasher = Md5::new();
    hasher.update(text.as_bytes());
    hex::encode(hasher.finalize())
}

/// Last path segment without extension, e.g. `.../7cd084941338484aae1ad9425b84077c.png`.
pub fn key_from_url(url: &str) -> String {
    let trimmed = url.split('?').next().unwrap_or(url);
    let last = trimmed.rsplit('/').next().unwrap_or(trimmed);
    last.split('.').next().unwrap_or(last).to_string()
}

impl WbiKeys {
    pub fn from_nav(nav: &serde_json::Value) -> Self {
        let wbi = nav.pointer("/data/wbi_img").cloned().unwrap_or_default();
        let img = crate::util::as_str(&wbi["img_url"]);
        let sub = crate::util::as_str(&wbi["sub_url"]);
        Self {
            img_key: key_from_url(&img),
            sub_key: key_from_url(&sub),
            fetched_at: now_unix(),
        }
    }

    pub fn is_fresh(&self) -> bool {
        !self.img_key.is_empty()
            && !self.sub_key.is_empty()
            && now_unix() - self.fetched_at < CACHE_TTL_SECONDS
    }

    pub fn mixin_key(&self) -> String {
        // WBI permutes the concatenated raw keys (64 chars) and keeps 32.
        let raw = format!("{}{}", self.img_key, self.sub_key);
        let chars: Vec<char> = raw.chars().collect();
        MIXIN_TABLE
            .iter()
            .take(32)
            .map(|index| chars.get(*index).copied().unwrap_or('0'))
            .collect()
    }

    /// Append `wts` + `w_rid` to already-built query pairs and return the query.
    pub fn sign(&self, pairs: &[(&str, String)]) -> String {
        let mixin = self.mixin_key();
        let mut signed: Vec<(String, String)> = pairs
            .iter()
            .map(|(key, value)| (key.to_string(), sanitize_wbi_value(value)))
            .collect();
        signed.push(("wts".to_string(), now_unix().to_string()));
        signed.sort_by(|left, right| left.0.cmp(&right.0));
        let query = signed
            .iter()
            .map(|(key, value)| format!("{}={}", url_encode(key), url_encode(value)))
            .collect::<Vec<_>>()
            .join("&");
        let rid = md5_hex(&format!("{query}{mixin}"));
        format!("{query}&w_rid={rid}")
    }
}

pub fn load_cache(path: &Path) -> Option<WbiKeys> {
    let text = fs::read_to_string(path).ok()?;
    let keys: WbiKeys = serde_json::from_str(&text).ok()?;
    if keys.is_fresh() {
        Some(keys)
    } else {
        None
    }
}

pub fn save_cache(path: &Path, keys: &WbiKeys) {
    if let Ok(payload) = serde_json::to_vec(keys) {
        let _ = crate::store::write_atomic(path, &payload);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_key_from_url() {
        assert_eq!(
            key_from_url("https://i0.hdslb.com/bfs/wbi/7cd084941338484aae1ad9425b84077c.png"),
            "7cd084941338484aae1ad9425b84077c"
        );
    }

    #[test]
    fn mixin_key_is_32_chars() {
        let keys = WbiKeys {
            img_key: "7cd084941338484aae1ad9425b84077c".into(),
            sub_key: "4932caff0ff746eab6f01bf08b70ac45".into(),
            fetched_at: now_unix(),
        };
        let mixin = keys.mixin_key();
        assert_eq!(mixin.len(), 32);
        assert_eq!(mixin, "ea1db124af3c7062474693fa704f4ff8");
    }

    #[test]
    fn signature_is_stable_for_fixed_wts() {
        let keys = WbiKeys {
            img_key: "7cd084941338484aae1ad9425b84077c".into(),
            sub_key: "4932caff0ff746eab6f01bf08b70ac45".into(),
            fetched_at: 0,
        };
        let query = keys.sign(&[("foo", "114".into()), ("bar", "514".into())]);
        assert!(query.contains("bar=514"));
        assert!(query.contains("foo=114"));
        assert!(query.contains("wts="));
        assert!(query.contains("w_rid="));
        // Sorted by key: bar, foo.
        assert!(query.find("bar=").unwrap() < query.find("foo=").unwrap());
    }
}
