//! High-level service layer — Rust rewrite of official `MemoryRuntime` /
//! `MemoryService` core flows (capture / search / get / save / promote / stats).

use std::sync::Arc;

use serde_json::{json, Value};

use crate::error::{MemoryError, Result};
use crate::store::Memory;
use crate::types::*;

#[derive(Clone)]
pub struct MemoryRuntime {
    pub memory: Arc<Memory>,
}

impl MemoryRuntime {
    pub fn new(memory: Memory) -> Self {
        Self {
            memory: Arc::new(memory),
        }
    }

    /// `memory_search`: layered FTS recall with active-entity awareness.
    pub fn memory_search(&self, params: &Value) -> Result<Value> {
        let query = params.get("query").and_then(Value::as_str).unwrap_or("");
        let limit = params
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(5)
            .max(1) as usize;
        let hits = self.memory.recall(query, limit)?;
        Ok(json!({
            "query": query,
            "count": hits.len(),
            "results": hits,
        }))
    }

    /// `memory_get`: read a path (node/atom/entity) with optional line slicing.
    pub fn memory_get(&self, params: &Value) -> Result<Value> {
        let path = params
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| MemoryError::InvalidArgument("missing path".into()))?;
        let start = params.get("start").and_then(Value::as_u64).unwrap_or(0) as usize;
        let lines = params.get("lines").and_then(Value::as_u64).map(|x| x as usize);

        if let Some(node) = self.memory.get_node(path)? {
            let content = slice_lines(&node.content, start, lines);
            return Ok(json!({ "path": path, "content": content, "level": node.level.as_str() }));
        }
        if let Some(atom) = self.memory.get_atom(path)? {
            return Ok(json!({ "path": path, "content": atom.assertion, "atom": atom }));
        }
        if let Some(entity) = self.memory.find_entity_by_name(path)? {
            let page = self.memory.get_entity_page(&entity.id)?;
            let content = page
                .as_ref()
                .map(|p| slice_lines(&p.summary_markdown, start, lines))
                .unwrap_or_default();
            return Ok(json!({ "path": path, "content": content, "entity": entity, "page": page }));
        }
        Err(MemoryError::NotFound(path.to_string()))
    }

    /// `memory_save`: store a memory tree node (or write text under a topic).
    pub fn memory_save(&self, params: &Value) -> Result<Value> {
        let content = params
            .get("content")
            .and_then(Value::as_str)
            .ok_or_else(|| MemoryError::InvalidArgument("missing content".into()))?;
        let topic = params.get("topic").and_then(Value::as_str).map(str::to_string);
        let conversation_id = params
            .get("conversation_id")
            .and_then(Value::as_str)
            .map(str::to_string);
        let id = params
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(Memory::new_id);
        let parent_id = params
            .get("parent_id")
            .and_then(Value::as_str)
            .map(str::to_string);
        let level = match params.get("level").and_then(Value::as_str) {
            Some("branch") => NodeLevel::Branch,
            Some("leaf") => NodeLevel::Leaf,
            _ => NodeLevel::Root,
        };
        let node = MemoryNode {
            id,
            parent_id,
            level,
            content: content.to_string(),
            topic,
            conversation_id,
            created_at: now_utc(),
            updated_at: now_utc(),
            metadata: JsonMap::new(),
            atom_id: None,
        };
        let saved = self.memory.store(node)?;
        Ok(json!({ "ok": true, "node": saved }))
    }

    /// `memory_capture`: capture raw events (idempotent by capture_key).
    pub fn memory_capture(&self, params: &Value) -> Result<Value> {
        let events_val = params
            .get("events")
            .and_then(Value::as_array)
            .ok_or_else(|| MemoryError::InvalidArgument("missing events[]".into()))?;
        let mut events = Vec::with_capacity(events_val.len());
        let mut keys = Vec::with_capacity(events_val.len());
        for (i, v) in events_val.iter().enumerate() {
            events.push(raw_from_json(v, i)?);
            keys.push(
                params
                    .get("capture_keys")
                    .and_then(Value::as_array)
                    .and_then(|a| a.get(i))
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .unwrap_or_default(),
            );
        }
        let has_keys = keys.iter().any(|k| !k.is_empty());
        let inserted = self
            .memory
            .capture_raw_batch(&events, if has_keys { Some(&keys) } else { None })?;
        Ok(json!({ "ok": true, "inserted": inserted, "received": events.len() }))
    }

    /// `memory_promote`: promote pending candidates into atoms + entities + journal.
    pub fn memory_promote(&self, params: &Value) -> Result<Value> {
        let ids: Vec<String> = params
            .get("candidate_ids")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let candidates = self.memory.list_candidates(Some("pending"), 10_000)?;
        let mut promoted = 0usize;
        for cand in candidates.iter().filter(|c| ids.is_empty() || ids.contains(&c.id)) {
            let entity_id = cand
                .target_entity_id
                .clone()
                .unwrap_or_else(|| Memory::deterministic_id(&format!("entity:{}", cand.subject_name)));

            // Ensure entity exists.
            if self.memory.find_entity_by_name(&cand.subject_name)?.is_none() {
                let entity = Entity {
                    id: entity_id.clone(),
                    entity_type: cand.subject_entity_type.clone(),
                    canonical_name: cand.subject_name.clone(),
                    aliases: vec![],
                    atom_count: 0,
                    last_promoted_at: None,
                    created_at: now_utc(),
                };
                self.memory.add_entity(entity)?;
            }
            let atom = AtomCard {
                id: Memory::deterministic_id(&format!("atom:{}", cand.id)),
                entity_id: entity_id.clone(),
                candidate_id: cand.id.clone(),
                raw_event_ids: cand.raw_event_ids.clone(),
                assertion: cand.assertion.clone(),
                verbatim_quote: cand.verbatim_quote.clone(),
                quote_event_id: cand.quote_event_id.clone(),
                search_terms: vec![],
                occurred_at: cand.created_at,
                confidence: cand.confidence.clone(),
                importance: cand.importance.clone(),
                created_at: now_utc(),
                superseded_by: None,
                deprecated_at: None,
            };
            self.memory.add_atom(atom.clone())?;
            self.memory.add_alias(Alias {
                alias: cand.subject_name.clone(),
                entity_id: entity_id.clone(),
                entity_type: cand.subject_entity_type.clone(),
                created_by: "auto".into(),
                created_at: now_utc(),
            })?;
            self.memory.append_journal(JournalEntry {
                id: Memory::new_id(),
                timestamp: now_utc(),
                action: "promote".into(),
                actor: "auto".into(),
                target_entity_id: Some(entity_id),
                target_atom_id: Some(atom.id),
                target_candidate_id: Some(cand.id.clone()),
                before: None,
                after: Some(serde_json::from_value(json!({ "assertion": atom.assertion })).unwrap_or_default()),
                note: String::new(),
            })?;
            promoted += 1;
        }
        self.memory
            .decide_candidates(&ids, "promoted", "auto")
            .ok();
        // Also mark all promoted candidates explicitly.
        let promoted_ids: Vec<String> = candidates
            .iter()
            .filter(|c| ids.is_empty() || ids.contains(&c.id))
            .map(|c| c.id.clone())
            .collect();
        self.memory
            .decide_candidates(&promoted_ids, "promoted", "auto")
            .ok();
        Ok(json!({ "ok": true, "promoted": promoted }))
    }

    pub fn stats(&self, _params: &Value) -> Result<Value> {
        self.memory.stats()
    }

    pub fn reindex(&self, _params: &Value) -> Result<Value> {
        self.memory.reindex()?;
        Ok(json!({ "ok": true }))
    }

    /// Dispatch an MCP-style tool call by name.
    pub fn dispatch(&self, tool: &str, params: &Value) -> Result<Value> {
        match tool {
            "memory_search" => self.memory_search(params),
            "memory_get" => self.memory_get(params),
            "memory_save" => self.memory_save(params),
            "memory_capture" | "memory_raws" => self.memory_capture(params),
            "memory_promote" => self.memory_promote(params),
            "stats" | "memory_stats" => self.stats(params),
            "reindex" => self.reindex(params),
            _ => Err(MemoryError::InvalidArgument(format!("unknown tool: {tool}"))),
        }
    }
}

fn slice_lines(s: &str, start: usize, lines: Option<usize>) -> String {
    let all: Vec<&str> = s.lines().collect();
    let end = match lines {
        Some(n) => start.saturating_add(n).min(all.len()),
        None => all.len(),
    };
    if start >= all.len() {
        return String::new();
    }
    all[start..end].join("\n")
}

fn raw_from_json(v: &Value, i: usize) -> Result<RawEvent> {
    let id = v
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| Memory::deterministic_id(&format!("raw:{i}:{}", v.to_string())));
    Ok(RawEvent {
        id,
        host: v
            .get("host")
            .and_then(Value::as_str)
            .unwrap_or("manual")
            .to_string(),
        session_id: v.get("session_id").and_then(Value::as_str).map(str::to_string),
        thread_id: v.get("thread_id").and_then(Value::as_str).map(str::to_string),
        user: v.get("user").and_then(Value::as_str).map(str::to_string),
        timestamp: v
            .get("timestamp")
            .and_then(Value::as_str)
            .map(parse_ts)
            .unwrap_or_else(now_utc),
        event_type: v
            .get("event_type")
            .and_then(Value::as_str)
            .unwrap_or("user_message")
            .to_string(),
        content: v
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        payload: v
            .get("payload")
            .and_then(Value::as_object)
            .map(|m| serde_json::from_value(Value::Object(m.clone())).unwrap_or_default())
            .unwrap_or_default(),
    })
}
