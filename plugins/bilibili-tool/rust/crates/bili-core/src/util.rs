//! Small dependency-free helpers: URL encoding, dates, hashing, HTML cleanup.

use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use crate::error::{BiliError, BiliResult};

pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Percent-encode a query value the way Bilibili's WBI signing expects.
pub fn url_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// WBI strips `!'()*` from values before signing.
pub fn sanitize_wbi_value(value: &str) -> String {
    value
        .chars()
        .filter(|ch| !matches!(ch, '!' | '\'' | '(' | ')' | '*'))
        .collect()
}

pub fn build_query(pairs: &[(&str, String)]) -> String {
    pairs
        .iter()
        .map(|(key, value)| format!("{}={}", url_encode(key), url_encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

/// Days-to-civil (Howard Hinnant) so we do not need a date crate.
pub fn date_parts(unix_seconds: i64) -> (i32, u32, u32) {
    let days = unix_seconds.div_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    (year as i32, month as u32, day as u32)
}

/// `YYYY-MM-DD` in Asia/Shanghai (UTC+8, no DST).
pub fn local_date(unix_seconds: i64) -> String {
    let (year, month, day) = date_parts(unix_seconds + 8 * 3600);
    format!("{year:04}-{month:02}-{day:02}")
}

pub fn local_datetime(unix_seconds: i64) -> String {
    let shifted = unix_seconds + 8 * 3600;
    let (year, month, day) = date_parts(shifted);
    let secs = shifted.rem_euclid(86_400);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}",
        secs / 3600,
        (secs % 3600) / 60,
        secs % 60
    )
}

pub fn sha256_file(path: &Path) -> BiliResult<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1024 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// Bilibili returns titles with `<em class="keyword">` highlight tags.
pub fn strip_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut inside = false;
    for ch in raw.chars() {
        match ch {
            '<' => inside = true,
            '>' => inside = false,
            other if !inside => out.push(other),
            _ => {}
        }
    }
    html_unescape(&out)
}

pub fn html_unescape(raw: &str) -> String {
    raw.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
}

/// Bilibili returns protocol-relative image URLs (`//i0.hdslb.com/...`).
pub fn normalize_url(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix("//") {
        format!("https://{rest}")
    } else {
        raw.to_string()
    }
}

/// Accept `BV...`, `av123` or a full video URL and return a bvid.
pub fn parse_bvid(input: &str) -> BiliResult<String> {
    let text = input.trim();
    if let Some(idx) = text.find("BV") {
        let candidate: String = text[idx..].chars().take(12).collect();
        if candidate.len() == 12 {
            return Ok(candidate);
        }
    }
    let lower = text.to_ascii_lowercase();
    if let Some(idx) = lower.find("av") {
        let digits: String = text[idx + 2..]
            .chars()
            .take_while(|ch| ch.is_ascii_digit())
            .collect();
        if !digits.is_empty() {
            return Ok(format!("av{digits}"));
        }
    }
    Err(BiliError::usage(format!("无法识别 BV 号或 av 号: {input}")))
}

pub fn as_i64(value: &serde_json::Value) -> i64 {
    value
        .as_i64()
        .or_else(|| value.as_u64().map(|n| n as i64))
        .or_else(|| value.as_str().and_then(|s| s.parse().ok()))
        .unwrap_or(0)
}

pub fn as_str(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Shrink free text for CLI summaries (single line, bounded length).
pub fn one_line(raw: &str, max_chars: usize) -> String {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= max_chars {
        collapsed
    } else {
        let mut out: String = collapsed.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_query_values() {
        assert_eq!(url_encode("a b&c"), "a%20b%26c");
        assert_eq!(sanitize_wbi_value("a!b'c(d)e*f"), "abcdef");
    }

    #[test]
    fn formats_local_dates() {
        // 2026-11-24T00:00:00Z → 08:00 the same day in UTC+8.
        assert_eq!(local_date(1_795_478_400), "2026-11-24");
        assert_eq!(local_datetime(1_795_478_400), "2026-11-24 08:00:00");
    }

    #[test]
    fn parses_video_ids() {
        assert_eq!(parse_bvid("BV1xx411c7mD").unwrap(), "BV1xx411c7mD");
        assert_eq!(
            parse_bvid("https://www.bilibili.com/video/BV1xx411c7mD?p=2").unwrap(),
            "BV1xx411c7mD"
        );
        assert_eq!(parse_bvid("av170001").unwrap(), "av170001");
        assert!(parse_bvid("nope").is_err());
    }
}
