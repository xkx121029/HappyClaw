//! Core storage layer — Rust rewrite of official `happyclaw_memory.core.Memory`.
//!
//! All SQL operates on the exact official schema/namespace so the Rust backend
//! can open and mutate a database created by the official Python backend (and
//! vice versa) without any migration.

use std::path::Path;
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::error::Result;
use crate::schema::{init_schema, register_fts_functions, segment_cjk, validate_namespace};
use crate::types::*;

pub struct Memory {
    conn: Mutex<Connection>,
    namespace: String,
}

impl Memory {
    /// Open (or create) a memory database at `path` under `namespace`.
    pub fn open(path: impl AsRef<Path>, namespace: &str) -> Result<Self> {
        validate_namespace(namespace)?;
        let conn = Connection::open(path)?;
        Self::from_connection(conn, namespace)
    }

    /// Read-only open for diagnostics: never creates tables, never migrates,
    /// never writes. Mirrors the Python host's `inspect_sqlite_storage`, which
    /// opens `mode=ro` and only counts rows. Returns `None` when the file does
    /// not exist yet (a fresh agent simply has no memory store).
    pub fn open_read_only(path: impl AsRef<Path>, namespace: &str) -> Result<Option<Self>> {
        validate_namespace(namespace)?;
        let path = path.as_ref();
        if !path.exists() {
            return Ok(None);
        }
        let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY;
        let conn = Connection::open_with_flags(path, flags)?;
        register_fts_functions(&conn)?;
        Ok(Some(Self {
            conn: Mutex::new(conn),
            namespace: namespace.to_string(),
        }))
    }

    /// `(row count, status)` for a namespaced table, matching the Python
    /// diagnostics contract: `ok` when the table exists, `missing` otherwise.
    pub fn table_count(&self, table: &str) -> Result<Option<i64>> {
        let c = self.conn.lock().unwrap();
        let name = format!("{}_{}", self.namespace, table);
        let exists: bool = c
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type='table' AND name = ?1",
                [&name],
                |_| Ok(true),
            )
            .unwrap_or(false);
        if !exists {
            return Ok(None);
        }
        let count: i64 = c.query_row(&format!("SELECT COUNT(*) FROM \"{name}\""), [], |r| r.get(0))?;
        Ok(Some(count))
    }

    /// Count rows of a specific column across a namespaced table.
    pub fn count_distinct(&self, table: &str, column: &str) -> Result<Option<i64>> {
        let c = self.conn.lock().unwrap();
        let name = format!("{}_{}", self.namespace, table);
        let exists: bool = c
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type='table' AND name = ?1",
                [&name],
                |_| Ok(true),
            )
            .unwrap_or(false);
        if !exists {
            return Ok(None);
        }
        let count: i64 = c.query_row(
            &format!("SELECT COUNT(DISTINCT \"{column}\") FROM \"{name}\""),
            [],
            |r| r.get(0),
        )?;
        Ok(Some(count))
    }

    /// Wrap an existing connection (e.g. shared control-plane DB).
    pub fn from_connection(conn: Connection, namespace: &str) -> Result<Self> {
        validate_namespace(namespace)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; PRAGMA busy_timeout=5000;",
        )?;
        register_fts_functions(&conn)?;
        init_schema(&conn, namespace)?;
        Ok(Self {
            conn: Mutex::new(conn),
            namespace: namespace.to_string(),
        })
    }

    pub fn namespace(&self) -> &str {
        &self.namespace
    }

    /// Deterministic UUID from a stable key (mirrors official worker-assigned ids).
    pub fn deterministic_id(key: &str) -> String {
        let mut h = Sha256::digest(key.as_bytes());
        let bytes = &mut h[..16];
        bytes[6] = (bytes[6] & 0x0f) | 0x40;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        Self::fmt_uuid(bytes)
    }

    /// Random UUIDv4 built from nanosecond clock + process id + counter entropy.
    pub fn new_id() -> String {
        use std::sync::atomic::{AtomicU64, Ordering};
        static CTR: AtomicU64 = AtomicU64::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        let pid = std::process::id() as u64;
        let c = CTR.fetch_add(1, Ordering::Relaxed);
        let mut buf = Vec::with_capacity(24);
        buf.extend_from_slice(&nanos.to_le_bytes());
        buf.extend_from_slice(&pid.to_le_bytes());
        buf.extend_from_slice(&c.to_le_bytes());
        let mut h = Sha256::digest(&buf);
        let bytes = &mut h[..16];
        bytes[6] = (bytes[6] & 0x0f) | 0x40;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        Self::fmt_uuid(bytes)
    }

    fn fmt_uuid(b: &[u8]) -> String {
        format!(
            "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
        )
    }

    fn j(v: &impl serde::Serialize) -> Result<String> {
        Ok(serde_json::to_string(v)?)
    }

    // -----------------------------------------------------------------------
    // Meta
    // -----------------------------------------------------------------------

    pub fn get_meta(&self, key: &str) -> Result<Option<String>> {
        let c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        Ok(c.query_row(
            &format!("SELECT value FROM {ns}_meta WHERE key = ?1"),
            [key],
            |r| r.get(0),
        )
        .optional()?)
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        let c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        c.execute(
            &format!("INSERT OR REPLACE INTO {ns}_meta (key, value) VALUES (?1, ?2)"),
            params![key, value],
        )?;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // MemoryNode tree
    // -----------------------------------------------------------------------

    pub fn store(&self, mut node: MemoryNode) -> Result<MemoryNode> {
        let now = now_utc();
        if node.id.is_empty() {
            node.id = Self::new_id();
        }
        node.created_at = now;
        node.updated_at = now;
        let c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        c.execute(
            &format!(
                "INSERT OR REPLACE INTO {ns}_memory_nodes
                 (id, parent_id, level, atom_id, content, topic, conversation_id, created_at, updated_at, metadata)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)"
            ),
            params![
                node.id,
                node.parent_id,
                node.level.as_str(),
                node.atom_id,
                node.content,
                node.topic,
                node.conversation_id,
                ts(&node.created_at),
                ts(&node.updated_at),
                Self::j(&node.metadata)?,
            ],
        )?;
        Ok(node)
    }

    pub fn get_node(&self, id: &str) -> Result<Option<MemoryNode>> {
        let c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        Ok(c.query_row(
            &format!("SELECT * FROM {ns}_memory_nodes WHERE id = ?1"),
            [id],
            |r| row_to_node(r),
        )
        .optional()?)
    }

    pub fn get_tree(&self) -> Result<Vec<MemoryNode>> {
        let c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        let mut stmt = c.prepare(&format!("SELECT * FROM {ns}_memory_nodes ORDER BY created_at"))?;
        let rows = stmt.query_map([], |r| row_to_node(r))?;
        rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn delete_node(&self, id: &str, cascade: bool) -> Result<bool> {
        let c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        if cascade {
            let n = c.execute(
                &format!("DELETE FROM {ns}_memory_nodes WHERE id = ?1 OR parent_id = ?1"),
                [id],
            )?;
            return Ok(n > 0);
        }
        let n = c.execute(&format!("DELETE FROM {ns}_memory_nodes WHERE id = ?1"), [id])?;
        Ok(n > 0)
    }

    // -----------------------------------------------------------------------
    // L0 Raw events (append-only, idempotent capture_key dedup)
    // -----------------------------------------------------------------------

    pub fn add_raw(&self, event: RawEvent) -> Result<RawEvent> {
        self.capture_raw_batch(&[event.clone()], None)?;
        Ok(event)
    }

    /// Idempotent batch insert using `capture_key` dedup (official `capture_raw_batch`).
    pub fn capture_raw_batch(
        &self,
        events: &[RawEvent],
        capture_keys: Option<&[String]>,
    ) -> Result<usize> {
        let mut c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        let tx = c.transaction()?;
        let mut inserted = 0usize;
        for (i, ev) in events.iter().enumerate() {
            let key = capture_keys.and_then(|k| k.get(i)).cloned();
            if let Some(ref k) = key {
                let exists: bool = tx
                    .query_row(
                        &format!("SELECT 1 FROM {ns}_raw_capture_keys WHERE capture_key = ?1"),
                        [k],
                        |_| Ok(true),
                    )
                    .unwrap_or(false);
                if exists {
                    continue;
                }
            }
            tx.execute(
                &format!(
                    "INSERT OR IGNORE INTO {ns}_raw_events
                     (id, host, session_id, thread_id, user, timestamp, event_type, content, payload)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"
                ),
                params![
                    ev.id,
                    ev.host,
                    ev.session_id,
                    ev.thread_id,
                    ev.user,
                    ts(&ev.timestamp),
                    ev.event_type,
                    ev.content,
                    Self::j(&ev.payload)?,
                ],
            )?;
            if let Some(k) = key {
                tx.execute(
                    &format!(
                        "INSERT OR REPLACE INTO {ns}_raw_capture_keys (capture_key, raw_id, policy)
                         VALUES (?1, ?2, NULL)"
                    ),
                    params![k, ev.id],
                )?;
            }
            inserted += 1;
        }
        tx.commit()?;
        Ok(inserted)
    }

    pub fn get_raw(&self, event_id: &str) -> Result<Option<RawEvent>> {
        if event_id.is_empty() {
            return Ok(None);
        }
        let c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        Ok(c.query_row(
            &format!("SELECT * FROM {ns}_raw_events WHERE id = ?1"),
            [event_id],
            row_to_raw,
        )
        .optional()?)
    }

    pub fn list_raw(&self, limit: usize, session_id: Option<&str>) -> Result<Vec<RawEvent>> {
        let c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        let sql = match session_id {
            Some(_) => format!(
                "SELECT * FROM {ns}_raw_events WHERE session_id = ?1 ORDER BY timestamp DESC LIMIT ?2"
            ),
            None => format!(
                "SELECT * FROM {ns}_raw_events ORDER BY timestamp DESC LIMIT ?1"
            ),
        };
        let mut stmt = c.prepare(&sql)?;
        let rows = match session_id {
            Some(s) => stmt.query_map(params![s, limit as i64], row_to_raw)?,
            None => stmt.query_map(params![limit as i64], row_to_raw)?,
        };
        rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
    }

    /// Listing with optional `timestamp > after` cursor, matching the
    /// dashboard `list_raw_events` paging contract.
    pub fn list_raw_events(
        &self,
        limit: usize,
        event_type: Option<&str>,
        after: Option<i64>,
    ) -> Result<Vec<RawEvent>> {
        let c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        let mut sql = format!("SELECT * FROM {ns}_raw_events WHERE 1=1");
        let mut args: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        if let Some(et) = event_type {
            sql.push_str(" AND event_type = ?");
            args.push(Box::new(et.to_string()));
        }
        if let Some(a) = after {
            sql.push_str(" AND timestamp > ?");
            args.push(Box::new(a));
        }
        sql.push_str(" ORDER BY timestamp DESC LIMIT ?");
        args.push(Box::new(limit as i64));
        let refs: Vec<&dyn rusqlite::ToSql> = args.iter().map(|b| b.as_ref()).collect();
        let mut stmt = c.prepare(&sql)?;
        let rows = stmt.query_map(refs.as_slice(), row_to_raw)?;
        rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
    }

    // -----------------------------------------------------------------------
    // L1 Candidates
    // -----------------------------------------------------------------------

    pub fn add_candidates(&self, candidates: &[Candidate]) -> Result<usize> {
        let mut c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        let tx = c.transaction()?;
        for cand in candidates {
            tx.execute(
                &format!(
                    "INSERT OR IGNORE INTO {ns}_candidates
                     (id, raw_event_ids, candidate_type, status, title, assertion, verbatim_quote,
                      quote_event_id, subject_name, subject_entity_type, target_entity_id,
                      confidence, importance, recommended_action, promotion_reason, extractor_version,
                      created_at, decided_at, decided_by, session_id, payload)
                     VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21)"
                ),
                params![
                    cand.id,
                    Self::j(&cand.raw_event_ids)?,
                    cand.candidate_type,
                    cand.status,
                    cand.title,
                    cand.assertion,
                    cand.verbatim_quote,
                    cand.quote_event_id,
                    cand.subject_name,
                    cand.subject_entity_type,
                    cand.target_entity_id,
                    cand.confidence,
                    cand.importance,
                    cand.recommended_action,
                    cand.promotion_reason,
                    cand.extractor_version,
                    ts(&cand.created_at),
                    cand.decided_at.as_ref().map(ts),
                    cand.decided_by,
                    cand.session_id,
                    Self::j(&cand.payload)?,
                ],
            )?;
        }
        let n = candidates.len();
        tx.commit()?;
        Ok(n)
    }

    /// Raw diagnostics for the read-only storage check: `(page_size, page_count,
    /// freelist_count, auto_vacuum)` straight from SQLite pragmas.
    pub fn pragma_stats(&self) -> Result<(i64, i64, i64, i64)> {
        let c = self.conn.lock().unwrap();
        let one = |sql: &str| -> Result<i64> {
            Ok(c.query_row(sql, [], |r| r.get::<_, i64>(0))?)
        };
        Ok((
            one("PRAGMA page_size")?,
            one("PRAGMA page_count")?,
            one("PRAGMA freelist_count")?,
            one("PRAGMA auto_vacuum")?,
        ))
    }

    /// Every table name declared in `sqlite_master` (used to detect residual
    /// namespaces in the shared-file check).
    pub fn table_names(&self) -> Result<Vec<String>> {
        let c = self.conn.lock().unwrap();
        let mut stmt = c.prepare("SELECT name FROM sqlite_master WHERE type='table'")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
    }

    /// Count rows of a namespaced table filtered by an optional equality clause
    /// on one column; returns `None` when the table is absent.
    pub fn count_where(
        &self,
        table: &str,
        column: &str,
        value: Option<&str>,
    ) -> Result<Option<i64>> {
        let c = self.conn.lock().unwrap();
        let name = format!("{}_{}", self.namespace, table);
        let exists: bool = c
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type='table' AND name = ?1",
                [&name],
                |_| Ok(true),
            )
            .unwrap_or(false);
        if !exists {
            return Ok(None);
        }
        let count: i64 = match value {
            Some(v) => c.query_row(
                &format!("SELECT COUNT(*) FROM \"{name}\" WHERE \"{column}\" = ?1"),
                [v],
                |r| r.get(0),
            )?,
            None => c.query_row(&format!("SELECT COUNT(*) FROM \"{name}\""), [], |r| r.get(0))?,
        };
        Ok(Some(count))
    }

    pub fn list_candidates(&self, status: Option<&str>, limit: usize) -> Result<Vec<Candidate>> {
        let c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        let sql = match status {
            Some(_) => format!(
                "SELECT * FROM {ns}_candidates WHERE status = ?1 ORDER BY created_at DESC LIMIT ?2"
            ),
            None => format!(
                "SELECT * FROM {ns}_candidates ORDER BY created_at DESC LIMIT ?1"
            ),
        };
        let mut stmt = c.prepare(&sql)?;
        let rows = match status {
            Some(s) => stmt.query_map(params![s, limit as i64], row_to_candidate)?,
            None => stmt.query_map(params![limit as i64], row_to_candidate)?,
        };
        rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
    }

    /// Mark candidates promoted/rejected and journal the decision.
    pub fn decide_candidates(&self, ids: &[String], status: &str, decided_by: &str) -> Result<usize> {
        let mut c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        let tx = c.transaction()?;
        let now = ts(&now_utc());
        let mut n = 0;
        for id in ids {
            let changed = tx.execute(
                &format!(
                    "UPDATE {ns}_candidates SET status = ?1, decided_at = ?2, decided_by = ?3
                     WHERE id = ?4 AND status = 'pending'"
                ),
                params![status, now, decided_by, id],
            )?;
            n += changed;
        }
        tx.commit()?;
        Ok(n)
    }

    // -----------------------------------------------------------------------
    // L2 Atoms (append-only with deprecation)
    // -----------------------------------------------------------------------

    pub fn add_atom(&self, atom: AtomCard) -> Result<AtomCard> {
        let c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        c.execute(
            &format!(
                "INSERT OR REPLACE INTO {ns}_atoms
                 (id, entity_id, candidate_id, raw_event_ids, assertion, verbatim_quote,
                  quote_event_id, search_terms, occurred_at, confidence, importance,
                  superseded_by, deprecated_at, created_at)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)"
            ),
            params![
                atom.id,
                atom.entity_id,
                atom.candidate_id,
                Self::j(&atom.raw_event_ids)?,
                atom.assertion,
                atom.verbatim_quote,
                atom.quote_event_id,
                Self::j(&atom.search_terms)?,
                ts(&atom.occurred_at),
                atom.confidence,
                atom.importance,
                atom.superseded_by,
                atom.deprecated_at.as_ref().map(ts),
                ts(&atom.created_at),
            ],
        )?;
        Ok(atom)
    }

    pub fn get_atom(&self, id: &str) -> Result<Option<AtomCard>> {
        let c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        Ok(c.query_row(
            &format!("SELECT * FROM {ns}_atoms WHERE id = ?1"),
            [id],
            row_to_atom,
        )
        .optional()?)
    }

    pub fn list_atoms(&self, entity_id: Option<&str>, include_deprecated: bool, limit: usize) -> Result<Vec<AtomCard>> {
        let c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        let mut sql = format!("SELECT * FROM {ns}_atoms WHERE 1=1");
        let mut vals: Vec<rusqlite::types::Value> = Vec::new();
        if !include_deprecated {
            sql.push_str(" AND deprecated_at IS NULL");
        }
        if let Some(eid) = entity_id {
            sql.push_str(" AND entity_id = ?");
            vals.push(eid.to_string().into());
        }
        sql.push_str(" ORDER BY occurred_at DESC LIMIT ?");
        vals.push((limit as i64).into());
        let mut stmt = c.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(vals), row_to_atom)?;
        rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
    }

    /// Append-only update: create replacement atom and mark old one superseded.
    pub fn supersede_atom(&self, old_id: &str, mut new_atom: AtomCard) -> Result<AtomCard> {
        let mut c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        let tx = c.transaction()?;
        tx.execute(
            &format!(
                "INSERT OR REPLACE INTO {ns}_atoms
                 (id, entity_id, candidate_id, raw_event_ids, assertion, verbatim_quote,
                  quote_event_id, search_terms, occurred_at, confidence, importance,
                  superseded_by, deprecated_at, created_at)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)"
            ),
            params![
                new_atom.id, new_atom.entity_id, new_atom.candidate_id,
                Self::j(&new_atom.raw_event_ids)?, new_atom.assertion, new_atom.verbatim_quote,
                new_atom.quote_event_id, Self::j(&new_atom.search_terms)?,
                ts(&new_atom.occurred_at), new_atom.confidence, new_atom.importance,
                new_atom.superseded_by, new_atom.deprecated_at.as_ref().map(ts),
                ts(&new_atom.created_at),
            ],
        )?;
        let now = ts(&now_utc());
        tx.execute(
            &format!("UPDATE {ns}_atoms SET superseded_by = ?1, deprecated_at = ?2 WHERE id = ?3"),
            params![new_atom.id, now, old_id],
        )?;
        tx.commit()?;
        new_atom.superseded_by = None;
        new_atom.deprecated_at = None;
        Ok(new_atom)
    }

    // -----------------------------------------------------------------------
    // L3 Entities / Aliases / EntityPages
    // -----------------------------------------------------------------------

    pub fn add_entity(&self, entity: Entity) -> Result<Entity> {
        let c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        c.execute(
            &format!(
                "INSERT OR REPLACE INTO {ns}_entities
                 (id, entity_type, canonical_name, aliases, atom_count, last_promoted_at, created_at)
                 VALUES (?1,?2,?3,?4,?5,?6,?7)"
            ),
            params![
                entity.id, entity.entity_type, entity.canonical_name,
                Self::j(&entity.aliases)?, entity.atom_count,
                entity.last_promoted_at.as_ref().map(ts), ts(&entity.created_at),
            ],
        )?;
        Ok(entity)
    }

    pub fn find_entity_by_name(&self, name: &str) -> Result<Option<Entity>> {
        let c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        Ok(c.query_row(
            &format!("SELECT * FROM {ns}_entities WHERE canonical_name = ?1 COLLATE NOCASE"),
            [name],
            row_to_entity,
        )
        .optional()?)
    }

    pub fn list_entities(&self, limit: usize) -> Result<Vec<Entity>> {
        let c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        let mut stmt = c.prepare(&format!(
            "SELECT * FROM {ns}_entities ORDER BY atom_count DESC, created_at DESC LIMIT ?1"
        ))?;
        let rows = stmt.query_map(params![limit as i64], row_to_entity)?;
        rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn add_alias(&self, alias: Alias) -> Result<()> {
        let c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        c.execute(
            &format!(
                "INSERT OR IGNORE INTO {ns}_aliases (alias, entity_id, entity_type, created_by, created_at)
                 VALUES (?1,?2,?3,?4,?5)"
            ),
            params![
                alias.alias.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" "),
                alias.entity_id, alias.entity_type, alias.created_by, ts(&alias.created_at),
            ],
        )?;
        Ok(())
    }

    pub fn find_entity_by_alias(&self, alias: &str) -> Result<Option<Entity>> {
        let norm = alias.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
        let c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        Ok(c.query_row(
            &format!(
                "SELECT e.* FROM {ns}_entities e JOIN {ns}_aliases a ON a.entity_id = e.id
                 WHERE a.alias = ?1 LIMIT 1"
            ),
            [norm],
            row_to_entity,
        )
        .optional()?)
    }

    pub fn upsert_entity_page(&self, page: EntityPage) -> Result<()> {
        let c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        c.execute(
            &format!(
                "INSERT OR REPLACE INTO {ns}_entity_pages
                 (id, entity_id, summary_markdown, headline, topics, dirty,
                  regen_attempt_count, summary_version, mutation_version,
                  last_regen_at, last_user_edit_at, created_at, updated_at)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)"
            ),
            params![
                page.id, page.entity_id, page.summary_markdown, page.headline,
                Self::j(&page.topics)?, page.dirty as i64, page.regen_attempt_count,
                page.summary_version, page.mutation_version,
                page.last_regen_at.as_ref().map(ts), page.last_user_edit_at.as_ref().map(ts),
                ts(&page.created_at), ts(&page.updated_at),
            ],
        )?;
        Ok(())
    }

    pub fn get_entity_page(&self, entity_id: &str) -> Result<Option<EntityPage>> {
        let c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        Ok(c.query_row(
            &format!("SELECT * FROM {ns}_entity_pages WHERE entity_id = ?1"),
            [entity_id],
            row_to_entity_page,
        )
        .optional()?)
    }

    // -----------------------------------------------------------------------
    // L2.5 Episodes / Digests / Journal
    // -----------------------------------------------------------------------

    pub fn list_episodes(&self, limit: usize) -> Result<Vec<Episode>> {
        let c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        let mut stmt = c.prepare(&format!(
            "SELECT * FROM {ns}_episodes ORDER BY occurred_at DESC LIMIT ?1"
        ))?;
        let rows = stmt.query_map(params![limit as i64], row_to_episode)?;
        rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn add_episodes(&self, episodes: &[Episode]) -> Result<usize> {
        let mut c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        let tx = c.transaction()?;
        for ep in episodes {
            tx.execute(
                &format!(
                    "INSERT OR IGNORE INTO {ns}_episodes
                     (id, raw_event_ids, occurred_at, summary, verbatim_quote, quote_event_id,
                      emotion, intensity, people, topics, extractor_version, session_id, digest_ids, created_at)
                     VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)"
                ),
                params![
                    ep.id, Self::j(&ep.raw_event_ids)?, ts(&ep.occurred_at), ep.summary,
                    ep.verbatim_quote, ep.quote_event_id, ep.emotion, ep.intensity,
                    Self::j(&ep.people)?, Self::j(&ep.topics)?, ep.extractor_version,
                    ep.session_id, Self::j(&ep.digest_ids)?, ts(&ep.created_at),
                ],
            )?;
        }
        let n = episodes.len();
        tx.commit()?;
        Ok(n)
    }

    pub fn upsert_digest(&self, d: DigestRecord) -> Result<()> {
        let c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        c.execute(
            &format!(
                "INSERT OR REPLACE INTO {ns}_digests
                 (id, period_kind, period_key, period_start, period_end, markdown,
                  episode_ids, llm_version, created_at, updated_at)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)"
            ),
            params![
                d.id, d.period_kind, d.period_key, ts(&d.period_start), ts(&d.period_end),
                d.markdown, Self::j(&d.episode_ids)?, d.llm_version, ts(&d.created_at), ts(&d.updated_at),
            ],
        )?;
        Ok(())
    }

    pub fn append_journal(&self, entry: JournalEntry) -> Result<()> {
        let c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        c.execute(
            &format!(
                "INSERT OR REPLACE INTO {ns}_journal
                 (id, timestamp, action, actor, target_entity_id, target_atom_id,
                  target_candidate_id, before, after, note)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)"
            ),
            params![
                entry.id, ts(&entry.timestamp), entry.action, entry.actor,
                entry.target_entity_id, entry.target_atom_id, entry.target_candidate_id,
                entry.before.as_ref().map(Self::j).transpose()?,
                entry.after.as_ref().map(Self::j).transpose()?,
                entry.note,
            ],
        )?;
        Ok(())
    }

    pub fn list_journal(&self, limit: usize) -> Result<Vec<JournalEntry>> {
        let c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        let mut stmt = c.prepare(&format!(
            "SELECT * FROM {ns}_journal ORDER BY timestamp DESC LIMIT ?1"
        ))?;
        let rows = stmt.query_map(params![limit as i64], row_to_journal)?;
        rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
    }

    // -----------------------------------------------------------------------
    // Layered recall — FTS5 across atoms / episodes / raw events / candidates
    // -----------------------------------------------------------------------

    /// Recall with official priority: active atoms first, then episodes, then
    /// raw events / candidates as fallback. Deprecated atoms are excluded.
    pub fn recall(&self, query: &str, limit: usize) -> Result<Vec<RecallHit>> {
        let c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        let mut hits = Vec::new();

        // FTS5 bm25 ranking (lower = better); convert to positive score.
        let fts_query = sanitize_fts_query(query);
        if !fts_query.is_empty() {
            // L2 Atoms (primary recall layer)
            let sql = format!(
                "SELECT a.id, a.assertion, a.entity_id, a.verbatim_quote, a.occurred_at,
                        -bm25({ns}_atoms_fts) AS score
                 FROM {ns}_atoms_fts
                 JOIN {ns}_atoms a ON a.rowid = {ns}_atoms_fts.rowid
                 WHERE {ns}_atoms_fts MATCH ?1 AND a.deprecated_at IS NULL
                 ORDER BY score DESC LIMIT ?2"
            );
            if let Ok(mut stmt) = c.prepare(&sql) {
                if let Ok(rows) = stmt.query_map(params![fts_query, limit as i64], |r| {
                    Ok(RecallHit {
                        layer: "atom".into(),
                        id: r.get(0)?,
                        text: r.get(1)?,
                        score: r.get(5)?,
                        entity_id: r.get(2)?,
                        verbatim_quote: Some(r.get(3)?),
                        occurred_at: Some(parse_ts(&r.get::<_, String>(4)?)),
                    })
                }) {
                    for r in rows.flatten() {
                        hits.push(r);
                    }
                }
            }

            // L2.5 Episodes (diary)
            let sql = format!(
                "SELECT e.id, e.summary, -bm25({ns}_episodes_fts) AS score
                 FROM {ns}_episodes_fts
                 JOIN {ns}_episodes e ON e.rowid = {ns}_episodes_fts.rowid
                 WHERE {ns}_episodes_fts MATCH ?1
                 ORDER BY score DESC LIMIT ?2"
            );
            if let Ok(mut stmt) = c.prepare(&sql) {
                if let Ok(rows) = stmt.query_map(params![fts_query, limit as i64], |r| {
                    Ok(RecallHit {
                        layer: "episode".into(),
                        id: r.get(0)?,
                        text: r.get(1)?,
                        score: r.get(2)?,
                        entity_id: None,
                        verbatim_quote: None,
                        occurred_at: None,
                    })
                }) {
                    for r in rows.flatten() {
                        hits.push(r);
                    }
                }
            }

            // Memory tree nodes (official `search_memories`)
            let sql = format!(
                "SELECT n.id, n.content, -bm25({ns}_memory_fts) AS score
                 FROM {ns}_memory_fts
                 JOIN {ns}_memory_nodes n ON n.rowid = {ns}_memory_fts.rowid
                 WHERE {ns}_memory_fts MATCH ?1
                 ORDER BY score DESC LIMIT ?2"
            );
            if let Ok(mut stmt) = c.prepare(&sql) {
                if let Ok(rows) = stmt.query_map(params![fts_query, limit as i64], |r| {
                    Ok(RecallHit {
                        layer: "node".into(),
                        id: r.get(0)?,
                        text: r.get(1)?,
                        score: r.get(2)?,
                        entity_id: None,
                        verbatim_quote: None,
                        occurred_at: None,
                    })
                }) {
                    for r in rows.flatten() {
                        hits.push(r);
                    }
                }
            }

            // L0 Raw events (evidence fallback)
            if hits.len() < limit {
                let sql = format!(
                    "SELECT raw.id, raw.content, -bm25({ns}_raw_events_fts) AS score
                     FROM {ns}_raw_events_fts
                     JOIN {ns}_raw_events raw ON raw.rowid = {ns}_raw_events_fts.rowid
                     WHERE {ns}_raw_events_fts MATCH ?1
                     ORDER BY score DESC LIMIT ?2"
                );
                if let Ok(mut stmt) = c.prepare(&sql) {
                    if let Ok(rows) = stmt.query_map(params![fts_query, limit as i64], |r| {
                        Ok(RecallHit {
                            layer: "raw".into(),
                            id: r.get(0)?,
                            text: r.get(1)?,
                            score: r.get(2)?,
                            entity_id: None,
                            verbatim_quote: None,
                            occurred_at: None,
                        })
                    }) {
                        for r in rows.flatten() {
                            hits.push(r);
                        }
                    }
                }
            }
        }

        hits.sort_by(|a, b| b.score.total_cmp(&a.score));
        hits.truncate(limit);
        Ok(hits)
    }

    /// FTS search over atoms (official `search_atoms`).
    pub fn search_atoms(&self, query: &str, limit: usize) -> Result<Vec<AtomCard>> {
        let c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        let fts_query = sanitize_fts_query(query);
        if fts_query.is_empty() {
            return Ok(Vec::new());
        }
        let sql = format!(
            "SELECT a.* FROM {ns}_atoms_fts
             JOIN {ns}_atoms a ON a.rowid = {ns}_atoms_fts.rowid
             WHERE {ns}_atoms_fts MATCH ?1 AND a.deprecated_at IS NULL
             ORDER BY bm25({ns}_atoms_fts) LIMIT ?2"
        );
        let mut stmt = c.prepare(&sql)?;
        let rows = stmt.query_map(params![fts_query, limit as i64], row_to_atom)?;
        rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
    }

    pub fn stats(&self) -> Result<serde_json::Value> {
        let c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        let count = |table: &str| -> Result<i64> {
            Ok(c.query_row(&format!("SELECT COUNT(*) FROM {ns}_{table}"), [], |r| r.get(0))?)
        };
        Ok(serde_json::json!({
            "namespace": self.namespace,
            "memory_nodes": count("memory_nodes")?,
            "raw_events": count("raw_events")?,
            "candidates": count("candidates")?,
            "atoms": count("atoms")?,
            "entities": count("entities")?,
            "entity_pages": count("entity_pages")?,
            "episodes": count("episodes")?,
            "digests": count("digests")?,
            "journal": count("journal")?,
        }))
    }

    /// Rebuild all FTS5 indexes from content tables (official `reindex`).
    pub fn reindex(&self) -> Result<()> {
        let c = self.conn.lock().unwrap();
        let ns = &self.namespace;
        for (fts, table, cols) in [
            ("memory_fts", "memory_nodes", "content, topic"),
            ("raw_events_fts", "raw_events", "content"),
            ("candidates_fts", "candidates", "title, assertion, verbatim_quote"),
            ("atoms_fts", "atoms", "assertion, verbatim_quote, search_terms"),
            ("episodes_fts", "episodes", "summary, verbatim_quote, people, topics"),
        ] {
            let seg_cols: Vec<String> = cols
                .split(", ")
                .map(|col| format!("hm_cjk_seg({col})"))
                .collect();
            let seg_cols = seg_cols.join(", ");
            c.execute_batch(&format!(
                "INSERT INTO {ns}_{fts}({ns}_{fts}) VALUES('delete-all');
                 INSERT INTO {ns}_{fts}(rowid, {cols}) SELECT rowid, {seg_cols} FROM {ns}_{table};"
            ))?;
        }
        Ok(())
    }
}

/// Build a safe FTS5 MATCH phrase — 1:1 with official `fts_match_phrase`.
/// Segments CJK ideographs (matching the index-side `hm_cjk_seg`) and wraps
/// the whole expression in a quoted phrase.
pub fn sanitize_fts_query(q: &str) -> String {
    let seg = segment_cjk(Some(q)).unwrap_or_default();
    format!("\"{}\"", seg.replace('"', "\"\""))
}

fn j_to_map(s: &str) -> JsonMap {
    serde_json::from_str(s).unwrap_or_default()
}
fn j_to_vec(s: &str) -> Vec<String> {
    serde_json::from_str(s).unwrap_or_default()
}
fn j_opt_map(s: Option<String>) -> Option<JsonMap> {
    s.map(|x| serde_json::from_str(&x).unwrap_or_default())
}

fn row_to_node(r: &rusqlite::Row) -> rusqlite::Result<MemoryNode> {
    // Column order matches official schema:
    // id, parent_id, level, atom_id, content, topic, conversation_id,
    // created_at, updated_at, metadata
    Ok(MemoryNode {
        id: r.get(0)?,
        parent_id: r.get(1)?,
        level: NodeLevel::parse(&r.get::<_, String>(2)?),
        atom_id: r.get(3)?,
        content: r.get(4)?,
        topic: r.get(5)?,
        conversation_id: r.get(6)?,
        created_at: parse_ts(&r.get::<_, String>(7)?),
        updated_at: parse_ts(&r.get::<_, String>(8)?),
        metadata: j_to_map(&r.get::<_, String>(9)?),
    })
}

fn row_to_raw(r: &rusqlite::Row) -> rusqlite::Result<RawEvent> {
    Ok(RawEvent {
        id: r.get(0)?,
        host: r.get(1)?,
        session_id: r.get(2)?,
        thread_id: r.get(3)?,
        user: r.get(4)?,
        timestamp: parse_ts(&r.get::<_, String>(5)?),
        event_type: r.get(6)?,
        content: r.get(7)?,
        payload: j_to_map(&r.get::<_, String>(8)?),
    })
}

fn row_to_candidate(r: &rusqlite::Row) -> rusqlite::Result<Candidate> {
    Ok(Candidate {
        id: r.get(0)?,
        raw_event_ids: j_to_vec(&r.get::<_, String>(1)?),
        candidate_type: r.get(2)?,
        status: r.get(3)?,
        title: r.get(4)?,
        assertion: r.get(5)?,
        verbatim_quote: r.get(6)?,
        quote_event_id: r.get(7)?,
        subject_name: r.get(8)?,
        subject_entity_type: r.get(9)?,
        target_entity_id: r.get(10)?,
        confidence: r.get(11)?,
        importance: r.get(12)?,
        recommended_action: r.get(13)?,
        promotion_reason: r.get(14)?,
        extractor_version: r.get(15)?,
        created_at: parse_ts(&r.get::<_, String>(16)?),
        decided_at: r.get::<_, Option<String>>(17)?.as_deref().map(parse_ts),
        decided_by: r.get(18)?,
        session_id: r.get(19)?,
        payload: j_to_map(&r.get::<_, String>(20)?),
    })
}

fn row_to_atom(r: &rusqlite::Row) -> rusqlite::Result<AtomCard> {
    Ok(AtomCard {
        id: r.get(0)?,
        entity_id: r.get(1)?,
        candidate_id: r.get(2)?,
        raw_event_ids: j_to_vec(&r.get::<_, String>(3)?),
        assertion: r.get(4)?,
        verbatim_quote: r.get(5)?,
        quote_event_id: r.get(6)?,
        search_terms: j_to_vec(&r.get::<_, String>(7)?),
        occurred_at: parse_ts(&r.get::<_, String>(8)?),
        confidence: r.get(9)?,
        importance: r.get(10)?,
        superseded_by: r.get(11)?,
        deprecated_at: r.get::<_, Option<String>>(12)?.as_deref().map(parse_ts),
        created_at: parse_ts(&r.get::<_, String>(13)?),
    })
}

fn row_to_entity(r: &rusqlite::Row) -> rusqlite::Result<Entity> {
    Ok(Entity {
        id: r.get(0)?,
        entity_type: r.get(1)?,
        canonical_name: r.get(2)?,
        aliases: j_to_vec(&r.get::<_, String>(3)?),
        atom_count: r.get(4)?,
        last_promoted_at: r.get::<_, Option<String>>(5)?.as_deref().map(parse_ts),
        created_at: parse_ts(&r.get::<_, String>(6)?),
    })
}

fn row_to_entity_page(r: &rusqlite::Row) -> rusqlite::Result<EntityPage> {
    Ok(EntityPage {
        id: r.get(0)?,
        entity_id: r.get(1)?,
        summary_markdown: r.get(2)?,
        headline: r.get(3)?,
        topics: j_to_vec(&r.get::<_, String>(4)?),
        dirty: r.get::<_, i64>(5)? != 0,
        regen_attempt_count: r.get(6)?,
        summary_version: r.get(7)?,
        mutation_version: r.get(8)?,
        last_regen_at: r.get::<_, Option<String>>(9)?.as_deref().map(parse_ts),
        last_user_edit_at: r.get::<_, Option<String>>(10)?.as_deref().map(parse_ts),
        created_at: parse_ts(&r.get::<_, String>(11)?),
        updated_at: parse_ts(&r.get::<_, String>(12)?),
    })
}

fn row_to_episode(r: &rusqlite::Row) -> rusqlite::Result<Episode> {
    Ok(Episode {
        id: r.get(0)?,
        raw_event_ids: j_to_vec(&r.get::<_, String>(1)?),
        occurred_at: parse_ts(&r.get::<_, String>(2)?),
        summary: r.get(3)?,
        verbatim_quote: r.get(4)?,
        quote_event_id: r.get(5)?,
        emotion: r.get(6)?,
        intensity: r.get(7)?,
        people: j_to_vec(&r.get::<_, String>(8)?),
        topics: j_to_vec(&r.get::<_, String>(9)?),
        extractor_version: r.get(10)?,
        session_id: r.get(11)?,
        digest_ids: j_to_vec(&r.get::<_, String>(12)?),
        created_at: parse_ts(&r.get::<_, String>(13)?),
    })
}

fn row_to_journal(r: &rusqlite::Row) -> rusqlite::Result<JournalEntry> {
    Ok(JournalEntry {
        id: r.get(0)?,
        timestamp: parse_ts(&r.get::<_, String>(1)?),
        action: r.get(2)?,
        actor: r.get(3)?,
        target_entity_id: r.get(4)?,
        target_atom_id: r.get(5)?,
        target_candidate_id: r.get(6)?,
        before: j_opt_map(r.get(7)?),
        after: j_opt_map(r.get(8)?),
        note: r.get(9)?,
    })
}

// Silence unused import warning if Value not needed directly.
#[allow(dead_code)]
fn _value_marker(_: Value) {}
