//! Data model — 1:1 with official `happyclaw_memory.types` (v1.0.9).
//!
//! Layered memory: L0 RawEvent -> L1 Candidate -> L2 AtomCard -> L3 Entity /
//! EntityPage, with L2.5 Episode / Digest, L4 Journal, and the MemoryNode tree.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

pub type JsonMap = HashMap<String, serde_json::Value>;

/// UTC wall-clock time as seconds since the Unix epoch (aligned with the host's
/// `hc-core` convention: no date/time crate, ISO-8601 rendered by `hc_core::time`).
///
/// `{:?}`/`Display` of this value is an RFC3339-like UTC string with a `Z`
/// suffix, and its `Ord` is chronological (epoch seconds), so the type is a
/// drop-in replacement for the `Timestamp` this backend was prototyped with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(i64);

impl Timestamp {
    pub fn now() -> Self {
        Self(hc_core::now_secs())
    }

    pub fn from_secs(secs: i64) -> Self {
        Self(secs)
    }

    pub fn secs(&self) -> i64 {
        self.0
    }

    /// RFC3339 UTC representation (`2026-12-26T03:40:00Z`).
    pub fn to_rfc3339(&self) -> String {
        hc_core::time::format_utc(self.0)
    }
}

impl std::fmt::Display for Timestamp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.to_rfc3339())
    }
}

impl Serialize for Timestamp {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_rfc3339())
    }
}

impl<'de> Deserialize<'de> for Timestamp {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Ok(parse_ts(&text))
    }
}

pub fn now_utc() -> Timestamp {
    Timestamp::now()
}

/// Render a timestamp for the SQLite columns (RFC3339 UTC, same as official
/// Python's `datetime.isoformat()` with an explicit `Z`).
pub fn ts(dt: &Timestamp) -> String {
    dt.to_rfc3339()
}

/// Parse an ISO-8601 / RFC3339 timestamp; unparseable input falls back to now.
pub fn parse_ts(s: &str) -> Timestamp {
    let bytes = s.as_bytes();
    // Minimal RFC3339 parser: YYYY-MM-DD[T ]HH:MM:SS[.fff][Z|±HH:MM]
    let digits = |range: std::ops::Range<usize>| -> Option<i64> {
        if bytes.len() < range.end {
            return None;
        }
        let mut value: i64 = 0;
        for &b in &bytes[range] {
            if !b.is_ascii_digit() {
                return None;
            }
            value = value * 10 + i64::from(b - b'0');
        }
        Some(value)
    };
    let Some(year) = digits(0..4) else {
        return Timestamp::now();
    };
    if bytes.get(4) != Some(&b'-') || bytes.get(7) != Some(&b'-') {
        return Timestamp::now();
    }
    let (Some(month), Some(day)) = (digits(5..7), digits(8..10)) else {
        return Timestamp::now();
    };
    if bytes.len() < 19 || (bytes[10] != b'T' && bytes[10] != b' ') || bytes[13] != b':' || bytes[16] != b':' {
        return Timestamp::now();
    }
    let (Some(hour), Some(minute), Some(second)) = (digits(11..13), digits(14..16), digits(17..19)) else {
        return Timestamp::now();
    };
    let mut rest = 19;
    if bytes.get(rest) == Some(&b'.') {
        rest += 1;
        while rest < bytes.len() && bytes[rest].is_ascii_digit() {
            rest += 1;
        }
    }
    // Days since epoch (Howard Hinnant's days_from_civil).
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    let mut secs = days * 86_400 + hour * 3_600 + minute * 60 + second;
    // Optional timezone suffix.
    if let Some(&b) = bytes.get(rest) {
        if b == b'+' || b == b'-' {
            if let (Some(oh), Some(om)) = (digits(rest + 1..rest + 3), digits(rest + 4..rest + 6)) {
                let offset = oh * 3_600 + om * 60;
                if b == b'+' {
                    secs -= offset;
                } else {
                    secs += offset;
                }
            }
        }
    }
    Timestamp(secs)
}

// ---------------------------------------------------------------------------
// Memory tree
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum NodeLevel {
    Root,
    Branch,
    Leaf,
}

impl NodeLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            NodeLevel::Root => "root",
            NodeLevel::Branch => "branch",
            NodeLevel::Leaf => "leaf",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s {
            "branch" => NodeLevel::Branch,
            "leaf" => NodeLevel::Leaf,
            _ => NodeLevel::Root,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryNode {
    pub id: String,
    pub parent_id: Option<String>,
    pub level: NodeLevel,
    pub content: String,
    pub topic: Option<String>,
    pub conversation_id: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[serde(default)]
    pub metadata: JsonMap,
    pub atom_id: Option<String>,
}

// ---------------------------------------------------------------------------
// L0 Raw events
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawEvent {
    pub id: String,
    pub host: String,
    pub session_id: Option<String>,
    pub thread_id: Option<String>,
    pub user: Option<String>,
    pub timestamp: Timestamp,
    pub event_type: String,
    pub content: String,
    #[serde(default)]
    pub payload: JsonMap,
}

// ---------------------------------------------------------------------------
// L1 Candidates
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Candidate {
    pub id: String,
    pub raw_event_ids: Vec<String>,
    pub candidate_type: String,
    pub status: String,
    pub title: String,
    pub assertion: String,
    pub verbatim_quote: String,
    pub quote_event_id: String,
    pub subject_name: String,
    pub subject_entity_type: String,
    pub target_entity_id: Option<String>,
    pub confidence: String,
    pub importance: String,
    pub recommended_action: String,
    pub promotion_reason: String,
    pub extractor_version: String,
    pub created_at: Timestamp,
    pub decided_at: Option<Timestamp>,
    pub decided_by: Option<String>,
    pub session_id: Option<String>,
    #[serde(default)]
    pub payload: JsonMap,
}

// ---------------------------------------------------------------------------
// L2 Atoms
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AtomCard {
    pub id: String,
    pub entity_id: String,
    pub candidate_id: String,
    pub raw_event_ids: Vec<String>,
    pub assertion: String,
    pub verbatim_quote: String,
    pub quote_event_id: String,
    pub search_terms: Vec<String>,
    pub occurred_at: Timestamp,
    pub confidence: String,
    pub importance: String,
    pub created_at: Timestamp,
    pub superseded_by: Option<String>,
    pub deprecated_at: Option<Timestamp>,
}

// ---------------------------------------------------------------------------
// L3 Entities / Alias / EntityPage
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entity {
    pub id: String,
    pub entity_type: String,
    pub canonical_name: String,
    pub aliases: Vec<String>,
    pub atom_count: i64,
    pub last_promoted_at: Option<Timestamp>,
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Alias {
    pub alias: String,
    pub entity_id: String,
    pub entity_type: String,
    pub created_by: String,
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntityPage {
    pub id: String,
    pub entity_id: String,
    pub summary_markdown: String,
    pub headline: String,
    pub topics: Vec<String>,
    pub dirty: bool,
    pub regen_attempt_count: i64,
    pub summary_version: i64,
    pub mutation_version: i64,
    pub last_regen_at: Option<Timestamp>,
    pub last_user_edit_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

// ---------------------------------------------------------------------------
// L2.5 Episodes / Digests
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Episode {
    pub id: String,
    pub raw_event_ids: Vec<String>,
    pub occurred_at: Timestamp,
    pub summary: String,
    pub verbatim_quote: String,
    pub quote_event_id: String,
    pub emotion: String,
    pub intensity: i64,
    pub people: Vec<String>,
    pub topics: Vec<String>,
    pub extractor_version: String,
    pub session_id: Option<String>,
    pub digest_ids: Vec<String>,
    pub created_at: Timestamp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DigestRecord {
    pub id: String,
    pub period_kind: String,
    pub period_key: String,
    pub period_start: Timestamp,
    pub period_end: Timestamp,
    pub markdown: String,
    pub episode_ids: Vec<String>,
    pub llm_version: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

// ---------------------------------------------------------------------------
// L4 Journal
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JournalEntry {
    pub id: String,
    pub timestamp: Timestamp,
    pub action: String,
    pub actor: String,
    pub target_entity_id: Option<String>,
    pub target_atom_id: Option<String>,
    pub target_candidate_id: Option<String>,
    pub before: Option<JsonMap>,
    pub after: Option<JsonMap>,
    pub note: String,
}

// ---------------------------------------------------------------------------
// Thread active entity / state
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveEntity {
    pub thread_id: String,
    pub entity_id: String,
    pub last_seen_at: Timestamp,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreadSummary {
    pub thread_id: String,
    pub checkpoint_id: String,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

// ---------------------------------------------------------------------------
// Recall result
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecallHit {
    pub layer: String,
    pub id: String,
    pub text: String,
    pub score: f64,
    pub entity_id: Option<String>,
    pub verbatim_quote: Option<String>,
    pub occurred_at: Option<Timestamp>,
}
