//! SQLite schema — 1:1 with official `happyclaw_memory.storage.backends.sqlite`.
//!
//! Namespaced table prefix `{ns}_` allows multiple agents/scopes in one DB file,
//! identical to the official storage backend. FTS5 external-content tables plus
//! sync triggers are created for memory_nodes, raw_events, candidates, atoms,
//! and episodes.

use crate::error::{MemoryError, Result};
use rusqlite::Connection;

/// CJK ideograph ranges — identical to official `fts_text._CJK_CHAR_RE`.
fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3400..=0x4DBF   // Extension A
        | 0x4E00..=0x9FFF  // Unified Ideographs
        | 0xF900..=0xFAFF  // Compatibility Ideographs
    )
}

/// Official `hm_cjk_seg` SQL function: insert spaces around CJK ideographs.
pub fn segment_cjk(text: Option<&str>) -> Option<String> {
    text.map(|s| {
        if !s.chars().any(is_cjk) {
            return s.to_string();
        }
        let mut out = String::with_capacity(s.len() * 2);
        for c in s.chars() {
            if is_cjk(c) {
                out.push(' ');
                out.push(c);
                out.push(' ');
            } else {
                out.push(c);
            }
        }
        out
    })
}

/// Placeholder text that carries no searchable signal (official
/// `raw_search.IMAGE_PLACEHOLDERS`).
const IMAGE_PLACEHOLDERS: [&str; 3] = ["User sent an image.", "用户发送了图片。", "[image]"];

/// Whether a line is a serialized image block (official `_is_image_block`):
/// a JSON object whose `type` is an image block and which carries one of the
/// image payload fields.
fn is_image_block(line: &str) -> bool {
    if !line.starts_with('{') || !line.ends_with('}') {
        return false;
    }
    let Ok(block) = serde_json::from_str::<serde_json::Value>(line) else {
        return false;
    };
    let Some(obj) = block.as_object() else {
        return false;
    };
    let is_image_type = obj
        .get("type")
        .and_then(|v| v.as_str())
        .map(|t| matches!(t, "image" | "image_url" | "input_image"))
        .unwrap_or(false);
    if !is_image_type {
        return false;
    }
    ["base64", "data", "file_id", "image_url", "source", "url", "workspace_path"]
        .iter()
        .any(|field| obj.contains_key(*field))
}

/// Official `hm_raw_search_text` SQL function: project archived conversation
/// content into searchable text, dropping serialized image blocks and
/// image-only placeholders.
pub fn raw_search_text(content: &str) -> String {
    if !content.contains('{') && !content.contains('\n') {
        let text = content.trim();
        return if IMAGE_PLACEHOLDERS.contains(&text) {
            String::new()
        } else {
            text.to_string()
        };
    }
    let kept: Vec<&str> = content
        .split('\n')
        .filter(|line| {
            let stripped = line.trim();
            !IMAGE_PLACEHOLDERS.contains(&stripped) && !is_image_block(stripped)
        })
        .collect();
    kept.join("\n").trim().to_string()
}

/// Register the CJK segmentation function on a connection (official
/// `register_fts_functions`). MUST be called on every connection that writes
/// to FTS-synced tables.
pub fn register_fts_functions(conn: &Connection) -> Result<()> {
    conn.create_scalar_function(
        "hm_cjk_seg",
        1,
        rusqlite::functions::FunctionFlags::SQLITE_UTF8 | rusqlite::functions::FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let t: Option<String> = ctx.get(0)?;
            Ok(segment_cjk(t.as_deref()))
        },
    )?;
    // Official `raw_events` FTS triggers call `hm_cjk_seg(hm_raw_search_text(...))`;
    // registering it keeps writing to an official DB working.
    conn.create_scalar_function(
        "hm_raw_search_text",
        1,
        rusqlite::functions::FunctionFlags::SQLITE_UTF8 | rusqlite::functions::FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let t: Option<String> = ctx.get(0)?;
            Ok(t.map(|s| raw_search_text(&s)))
        },
    )?;
    Ok(())
}

/// Validate namespace prefix (defends against SQL injection in dynamic identifiers).
pub fn validate_namespace(ns: &str) -> Result<()> {
    if ns.is_empty()
        || !ns
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Err(MemoryError::InvalidNamespace(ns.to_string()));
    }
    Ok(())
}

/// FTS5 schema versions from the official backend (ADR-027).
pub const FTS_VERSIONS: &[(&str, &str)] = &[
    ("fts_version_memory_nodes", "1"),
    ("fts_version_raw_events", "1"),
    ("fts_version_candidates", "1"),
    ("fts_version_atoms", "1"),
    ("fts_version_episodes", "1"),
];

/// Create the full official schema for a namespace (idempotent).
pub fn init_schema(conn: &Connection, ns: &str) -> Result<()> {
    validate_namespace(ns)?;

    // Metadata / FTS version gate must run before CREATE TABLE on a new file.
    let meta_exists: bool = conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name = ?1",
            [format!("{ns}_meta")],
            |_| Ok(true),
        )
        .unwrap_or(false);
    if !meta_exists {
        conn.execute_batch(&format!(
            "BEGIN IMMEDIATE;
             CREATE TABLE IF NOT EXISTS {ns}_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);"
        ))?;
        let existing: bool = conn
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type='table' AND name IN (?1, ?2)",
                rusqlite::params![format!("{ns}_raw_events"), format!("{ns}_memory_nodes")],
                |_| Ok(true),
            )
            .unwrap_or(false);
        if !existing {
            let mut stmt = conn.prepare(&format!(
                "INSERT OR IGNORE INTO {ns}_meta (key, value) VALUES (?1, ?2)"
            ))?;
            for (k, v) in FTS_VERSIONS {
                stmt.execute(rusqlite::params![k, v])?;
            }
        }
        conn.execute_batch("COMMIT;")?;
    }

    conn.execute_batch(&format!(
        r#"
        CREATE TABLE IF NOT EXISTS {ns}_memory_nodes (
            id TEXT PRIMARY KEY,
            parent_id TEXT,
            level TEXT NOT NULL CHECK (level IN ('root', 'branch', 'leaf')),
            atom_id TEXT UNIQUE,
            content TEXT NOT NULL,
            topic TEXT,
            conversation_id TEXT,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            metadata TEXT NOT NULL DEFAULT '{{}}'
        );
        CREATE INDEX IF NOT EXISTS {ns}_memory_nodes_parent ON {ns}_memory_nodes(parent_id);
        CREATE INDEX IF NOT EXISTS {ns}_memory_nodes_level ON {ns}_memory_nodes(level);

        CREATE TABLE IF NOT EXISTS {ns}_raw_events (
            id TEXT PRIMARY KEY,
            host TEXT NOT NULL,
            session_id TEXT,
            thread_id TEXT,
            user TEXT,
            timestamp TEXT NOT NULL,
            event_type TEXT NOT NULL,
            content TEXT NOT NULL,
            payload TEXT NOT NULL DEFAULT '{{}}'
        );
        CREATE TABLE IF NOT EXISTS {ns}_raw_capture_keys (
            capture_key TEXT PRIMARY KEY,
            raw_id TEXT NOT NULL,
            policy TEXT
        ) WITHOUT ROWID;
        CREATE INDEX IF NOT EXISTS {ns}_raw_events_time ON {ns}_raw_events(timestamp);
        CREATE INDEX IF NOT EXISTS {ns}_raw_events_session ON {ns}_raw_events(session_id);
        CREATE INDEX IF NOT EXISTS {ns}_raw_events_thread ON {ns}_raw_events(thread_id);
        CREATE INDEX IF NOT EXISTS {ns}_raw_events_host ON {ns}_raw_events(host);
        CREATE INDEX IF NOT EXISTS {ns}_raw_events_type ON {ns}_raw_events(event_type);

        CREATE TABLE IF NOT EXISTS {ns}_candidates (
            id TEXT PRIMARY KEY,
            raw_event_ids TEXT NOT NULL,
            candidate_type TEXT NOT NULL,
            status TEXT NOT NULL,
            title TEXT NOT NULL,
            assertion TEXT NOT NULL,
            verbatim_quote TEXT NOT NULL,
            quote_event_id TEXT NOT NULL,
            subject_name TEXT NOT NULL,
            subject_entity_type TEXT NOT NULL,
            target_entity_id TEXT,
            confidence TEXT NOT NULL,
            importance TEXT NOT NULL,
            recommended_action TEXT NOT NULL,
            promotion_reason TEXT NOT NULL,
            extractor_version TEXT NOT NULL,
            created_at TEXT NOT NULL,
            decided_at TEXT,
            decided_by TEXT,
            session_id TEXT,
            payload TEXT NOT NULL DEFAULT '{{}}'
        );
        CREATE INDEX IF NOT EXISTS {ns}_candidates_status ON {ns}_candidates(status);
        CREATE INDEX IF NOT EXISTS {ns}_candidates_session ON {ns}_candidates(session_id);
        CREATE INDEX IF NOT EXISTS {ns}_candidates_target_entity ON {ns}_candidates(target_entity_id);
        CREATE INDEX IF NOT EXISTS {ns}_candidates_created_at ON {ns}_candidates(created_at);

        CREATE TABLE IF NOT EXISTS {ns}_atoms (
            id TEXT PRIMARY KEY,
            entity_id TEXT NOT NULL,
            candidate_id TEXT NOT NULL,
            raw_event_ids TEXT NOT NULL,
            assertion TEXT NOT NULL,
            verbatim_quote TEXT NOT NULL,
            quote_event_id TEXT NOT NULL,
            search_terms TEXT NOT NULL,
            occurred_at TEXT NOT NULL,
            confidence TEXT NOT NULL,
            importance TEXT NOT NULL,
            superseded_by TEXT,
            deprecated_at TEXT,
            created_at TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS {ns}_atoms_entity ON {ns}_atoms(entity_id);
        CREATE INDEX IF NOT EXISTS {ns}_atoms_importance ON {ns}_atoms(importance);
        CREATE INDEX IF NOT EXISTS {ns}_atoms_created_at ON {ns}_atoms(created_at);
        CREATE INDEX IF NOT EXISTS {ns}_atoms_superseded ON {ns}_atoms(superseded_by);

        CREATE TABLE IF NOT EXISTS {ns}_entities (
            id TEXT PRIMARY KEY,
            entity_type TEXT NOT NULL,
            canonical_name TEXT NOT NULL,
            aliases TEXT NOT NULL DEFAULT '[]',
            atom_count INTEGER NOT NULL DEFAULT 0,
            last_promoted_at TEXT,
            created_at TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS {ns}_entities_type ON {ns}_entities(entity_type);
        CREATE INDEX IF NOT EXISTS {ns}_entities_name ON {ns}_entities(canonical_name COLLATE NOCASE);

        CREATE TABLE IF NOT EXISTS {ns}_aliases (
            alias TEXT NOT NULL,
            entity_id TEXT NOT NULL,
            entity_type TEXT NOT NULL,
            created_by TEXT NOT NULL,
            created_at TEXT NOT NULL,
            PRIMARY KEY (alias, entity_id)
        );
        CREATE INDEX IF NOT EXISTS {ns}_aliases_alias ON {ns}_aliases(alias);
        CREATE INDEX IF NOT EXISTS {ns}_aliases_entity ON {ns}_aliases(entity_id);

        CREATE TABLE IF NOT EXISTS {ns}_entity_pages (
            id TEXT PRIMARY KEY,
            entity_id TEXT NOT NULL UNIQUE,
            summary_markdown TEXT NOT NULL DEFAULT '',
            headline TEXT NOT NULL DEFAULT '',
            topics TEXT NOT NULL DEFAULT '[]',
            dirty INTEGER NOT NULL DEFAULT 1,
            regen_attempt_count INTEGER NOT NULL DEFAULT 0,
            summary_version INTEGER NOT NULL DEFAULT 0,
            mutation_version INTEGER NOT NULL DEFAULT 0,
            last_regen_at TEXT,
            last_user_edit_at TEXT,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS {ns}_entity_pages_dirty ON {ns}_entity_pages(dirty);
        CREATE INDEX IF NOT EXISTS {ns}_entity_pages_updated ON {ns}_entity_pages(updated_at);
        CREATE INDEX IF NOT EXISTS {ns}_entity_pages_last_regen ON {ns}_entity_pages(last_regen_at);

        CREATE TABLE IF NOT EXISTS {ns}_thread_active_entities (
            thread_id TEXT NOT NULL,
            entity_id TEXT NOT NULL,
            last_seen_at TEXT NOT NULL,
            source TEXT NOT NULL DEFAULT 'recall_hit',
            PRIMARY KEY (thread_id, entity_id)
        );
        CREATE INDEX IF NOT EXISTS {ns}_thread_active_entities_seen
            ON {ns}_thread_active_entities(thread_id, last_seen_at DESC);

        CREATE TABLE IF NOT EXISTS {ns}_episodes (
            id TEXT PRIMARY KEY,
            raw_event_ids TEXT NOT NULL,
            occurred_at TEXT NOT NULL,
            summary TEXT NOT NULL,
            verbatim_quote TEXT NOT NULL,
            quote_event_id TEXT NOT NULL,
            emotion TEXT NOT NULL DEFAULT 'neutral',
            intensity INTEGER NOT NULL DEFAULT 1,
            people TEXT NOT NULL DEFAULT '[]',
            topics TEXT NOT NULL DEFAULT '[]',
            extractor_version TEXT NOT NULL,
            session_id TEXT,
            digest_ids TEXT NOT NULL DEFAULT '[]',
            created_at TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS {ns}_episodes_occurred ON {ns}_episodes(occurred_at);
        CREATE INDEX IF NOT EXISTS {ns}_episodes_session ON {ns}_episodes(session_id);
        CREATE INDEX IF NOT EXISTS {ns}_episodes_emotion ON {ns}_episodes(emotion);

        CREATE TABLE IF NOT EXISTS {ns}_digests (
            id TEXT PRIMARY KEY,
            period_kind TEXT NOT NULL,
            period_key TEXT NOT NULL,
            period_start TEXT NOT NULL,
            period_end TEXT NOT NULL,
            markdown TEXT NOT NULL,
            episode_ids TEXT NOT NULL DEFAULT '[]',
            llm_version TEXT NOT NULL,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            UNIQUE (period_kind, period_key)
        );
        CREATE INDEX IF NOT EXISTS {ns}_digests_period ON {ns}_digests(period_kind, period_key);
        CREATE INDEX IF NOT EXISTS {ns}_digests_start ON {ns}_digests(period_start);

        CREATE TABLE IF NOT EXISTS {ns}_journal (
            id TEXT PRIMARY KEY,
            timestamp TEXT NOT NULL,
            action TEXT NOT NULL,
            actor TEXT NOT NULL,
            target_entity_id TEXT,
            target_atom_id TEXT,
            target_candidate_id TEXT,
            before TEXT,
            after TEXT,
            note TEXT NOT NULL DEFAULT ''
        );
        CREATE INDEX IF NOT EXISTS {ns}_journal_time ON {ns}_journal(timestamp);
        CREATE INDEX IF NOT EXISTS {ns}_journal_action ON {ns}_journal(action);
        CREATE INDEX IF NOT EXISTS {ns}_journal_target_entity ON {ns}_journal(target_entity_id);
        CREATE INDEX IF NOT EXISTS {ns}_journal_target_atom ON {ns}_journal(target_atom_id);
        CREATE INDEX IF NOT EXISTS {ns}_journal_target_candidate ON {ns}_journal(target_candidate_id);
        "#
    ))?;

    conn.execute_batch(&format!(
        r#"
        CREATE VIRTUAL TABLE IF NOT EXISTS {ns}_memory_fts USING fts5(
            content, topic, content='{ns}_memory_nodes', content_rowid='rowid', tokenize='unicode61'
        );
        CREATE VIRTUAL TABLE IF NOT EXISTS {ns}_raw_events_fts USING fts5(
            content, content='{ns}_raw_events', content_rowid='rowid', tokenize='unicode61'
        );
        CREATE VIRTUAL TABLE IF NOT EXISTS {ns}_candidates_fts USING fts5(
            title, assertion, verbatim_quote, content='{ns}_candidates', content_rowid='rowid', tokenize='unicode61'
        );
        CREATE VIRTUAL TABLE IF NOT EXISTS {ns}_atoms_fts USING fts5(
            assertion, verbatim_quote, search_terms, content='{ns}_atoms', content_rowid='rowid', tokenize='unicode61'
        );
        CREATE VIRTUAL TABLE IF NOT EXISTS {ns}_episodes_fts USING fts5(
            summary, verbatim_quote, people, topics, content='{ns}_episodes', content_rowid='rowid', tokenize='unicode61'
        );
        "#
    ))?;

    create_fts_triggers(conn, ns)
}

/// FTS5 external-content sync triggers — same semantics as official backend,
/// including `hm_cjk_seg()` on every indexed value (official `_FTS_SYNC_SPECS`).
fn create_fts_triggers(conn: &Connection, ns: &str) -> Result<()> {
    conn.execute_batch(&format!(
        r#"
        CREATE TRIGGER IF NOT EXISTS {ns}_memory_nodes_ai AFTER INSERT ON {ns}_memory_nodes BEGIN
            INSERT INTO {ns}_memory_fts(rowid, content, topic)
                VALUES (new.rowid, hm_cjk_seg(new.content), hm_cjk_seg(COALESCE(new.topic, '')));
        END;
        CREATE TRIGGER IF NOT EXISTS {ns}_memory_nodes_ad AFTER DELETE ON {ns}_memory_nodes BEGIN
            INSERT INTO {ns}_memory_fts({ns}_memory_fts, rowid, content, topic)
                VALUES ('delete', old.rowid, hm_cjk_seg(old.content), hm_cjk_seg(COALESCE(old.topic, '')));
        END;
        CREATE TRIGGER IF NOT EXISTS {ns}_memory_nodes_au AFTER UPDATE ON {ns}_memory_nodes BEGIN
            INSERT INTO {ns}_memory_fts({ns}_memory_fts, rowid, content, topic)
                VALUES ('delete', old.rowid, hm_cjk_seg(old.content), hm_cjk_seg(COALESCE(old.topic, '')));
            INSERT INTO {ns}_memory_fts(rowid, content, topic)
                VALUES (new.rowid, hm_cjk_seg(new.content), hm_cjk_seg(COALESCE(new.topic, '')));
        END;

        CREATE TRIGGER IF NOT EXISTS {ns}_raw_events_ai AFTER INSERT ON {ns}_raw_events
            WHEN hm_cjk_seg(hm_raw_search_text(new.content)) <> ''
            BEGIN
            INSERT INTO {ns}_raw_events_fts(rowid, content)
                VALUES (new.rowid, hm_cjk_seg(hm_raw_search_text(new.content)));
        END;
        CREATE TRIGGER IF NOT EXISTS {ns}_raw_events_ad AFTER DELETE ON {ns}_raw_events
            WHEN hm_cjk_seg(hm_raw_search_text(old.content)) <> ''
            BEGIN
            INSERT INTO {ns}_raw_events_fts({ns}_raw_events_fts, rowid, content)
                VALUES ('delete', old.rowid, hm_cjk_seg(hm_raw_search_text(old.content)));
        END;

        CREATE TRIGGER IF NOT EXISTS {ns}_candidates_ai AFTER INSERT ON {ns}_candidates BEGIN
            INSERT INTO {ns}_candidates_fts(rowid, title, assertion, verbatim_quote)
                VALUES (new.rowid, hm_cjk_seg(new.title), hm_cjk_seg(new.assertion), hm_cjk_seg(new.verbatim_quote));
        END;
        CREATE TRIGGER IF NOT EXISTS {ns}_candidates_ad AFTER DELETE ON {ns}_candidates BEGIN
            INSERT INTO {ns}_candidates_fts({ns}_candidates_fts, rowid, title, assertion, verbatim_quote)
                VALUES ('delete', old.rowid, hm_cjk_seg(old.title), hm_cjk_seg(old.assertion), hm_cjk_seg(old.verbatim_quote));
        END;

        CREATE TRIGGER IF NOT EXISTS {ns}_atoms_ai AFTER INSERT ON {ns}_atoms BEGIN
            INSERT INTO {ns}_atoms_fts(rowid, assertion, verbatim_quote, search_terms)
                VALUES (new.rowid, hm_cjk_seg(new.assertion), hm_cjk_seg(new.verbatim_quote), hm_cjk_seg(new.search_terms));
        END;
        CREATE TRIGGER IF NOT EXISTS {ns}_atoms_ad AFTER DELETE ON {ns}_atoms BEGIN
            INSERT INTO {ns}_atoms_fts({ns}_atoms_fts, rowid, assertion, verbatim_quote, search_terms)
                VALUES ('delete', old.rowid, hm_cjk_seg(old.assertion), hm_cjk_seg(old.verbatim_quote), hm_cjk_seg(old.search_terms));
        END;

        CREATE TRIGGER IF NOT EXISTS {ns}_episodes_ai AFTER INSERT ON {ns}_episodes BEGIN
            INSERT INTO {ns}_episodes_fts(rowid, summary, verbatim_quote, people, topics)
                VALUES (new.rowid, hm_cjk_seg(new.summary), hm_cjk_seg(new.verbatim_quote), hm_cjk_seg(new.people), hm_cjk_seg(new.topics));
        END;
        CREATE TRIGGER IF NOT EXISTS {ns}_episodes_ad AFTER DELETE ON {ns}_episodes BEGIN
            INSERT INTO {ns}_episodes_fts({ns}_episodes_fts, rowid, summary, verbatim_quote, people, topics)
                VALUES ('delete', old.rowid, hm_cjk_seg(old.summary), hm_cjk_seg(old.verbatim_quote), hm_cjk_seg(old.people), hm_cjk_seg(old.topics));
        END;
        "#
    ))?;
    Ok(())
}
