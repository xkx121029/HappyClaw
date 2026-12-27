//! # hc-memory
//!
//! Rust rewrite of the official `happyclaw-memory` 1.0.9 layered memory backend.
//! Wire-compatible with the official SQLite schema (`{ns}_*` tables + FTS5
//! external-content indexes), so it can open and mutate official databases
//! directly and be dropped into `rust-host` as the `hc-memory` crate.
//!
//! Layers: L0 RawEvent -> L1 Candidate -> L2 AtomCard -> L3 Entity/EntityPage,
//! L2.5 Episode/Digest, L4 Journal, plus the MemoryNode tree.

pub mod error;
pub mod schema;
pub mod server;
pub mod service;
pub mod store;
pub mod types;

pub use error::{MemoryError, Result};
pub use schema::{init_schema, validate_namespace};
pub use service::MemoryRuntime;
pub use schema::segment_cjk;
pub use store::{sanitize_fts_query, Memory};
pub use types::*;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn mem() -> Memory {
        let dir = tempfile::tempdir().unwrap();
        Memory::open(dir.path().join("memory.sqlite"), "agent_default").unwrap()
    }

    #[test]
    fn schema_is_idempotent_and_namespaced() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("m.sqlite");
        let m = Memory::open(&p, "ns_a").unwrap();
        let m2 = Memory::open(&p, "ns_b").unwrap();
        assert_eq!(m.namespace(), "ns_a");
        assert_eq!(m2.namespace(), "ns_b");
        // Both namespaces coexist in one DB.
        m.set_meta("k", "a").unwrap();
        m2.set_meta("k", "b").unwrap();
        assert_eq!(m.get_meta("k").unwrap().as_deref(), Some("a"));
        assert_eq!(m2.get_meta("k").unwrap().as_deref(), Some("b"));
    }

    #[test]
    fn invalid_namespace_rejected() {
        let dir = tempfile::tempdir().unwrap();
        assert!(Memory::open(dir.path().join("m.sqlite"), "bad;DROP TABLE").is_err());
    }

    #[test]
    fn raw_capture_is_idempotent() {
        let m = mem();
        let ev = RawEvent {
            id: "raw-1".into(),
            host: "openclaw".into(),
            session_id: Some("s1".into()),
            thread_id: Some("t1".into()),
            user: Some("u1".into()),
            timestamp: now_utc(),
            event_type: "user_message".into(),
            content: "我妻子叫小丽".into(),
            payload: JsonMap::new(),
        };
        let n1 = m.capture_raw_batch(&[ev.clone()], Some(&["key-1".into()])).unwrap();
        let n2 = m.capture_raw_batch(&[ev], Some(&["key-1".into()])).unwrap();
        assert_eq!(n1, 1);
        assert_eq!(n2, 0);
        assert_eq!(m.list_raw(10, None).unwrap().len(), 1);
    }

    #[test]
    fn full_promotion_pipeline_and_recall() {
        let m = MemoryRuntime::new(mem());
        // Capture a raw event
        let cap = m
            .memory_capture(&json!({
                "events": [{
                    "id": "raw-2",
                    "host": "openclaw",
                    "content": "我妻子叫小丽，她喜欢喝茶",
                    "event_type": "user_message"
                }]
            }))
            .unwrap();
        assert_eq!(cap["inserted"], 1);

        // Store a candidate (as official extractor would)
        let cand = Candidate {
            id: "cand-1".into(),
            raw_event_ids: vec!["raw-2".into()],
            candidate_type: "Fact".into(),
            status: "pending".into(),
            title: "妻子的名字".into(),
            assertion: "用户的妻子叫小丽".into(),
            verbatim_quote: "我妻子叫小丽".into(),
            quote_event_id: "raw-2".into(),
            subject_name: "小丽".into(),
            subject_entity_type: "Person".into(),
            target_entity_id: None,
            confidence: "high".into(),
            importance: "high".into(),
            recommended_action: "promote".into(),
            promotion_reason: "explicit".into(),
            extractor_version: "1.0.9".into(),
            created_at: now_utc(),
            decided_at: None,
            decided_by: None,
            session_id: Some("s1".into()),
            payload: JsonMap::new(),
        };
        m.memory.add_candidates(&[cand]).unwrap();

        // Promote
        let prom = m.memory_promote(&json!({})).unwrap();
        assert_eq!(prom["promoted"], 1);
        assert_eq!(m.memory.stats().unwrap()["atoms"], 1);
        assert_eq!(m.memory.stats().unwrap()["entities"], 1);

        // Recall finds the atom via FTS5
        let hits = m
            .memory_search(&json!({ "query": "小丽", "limit": 5 }))
            .unwrap();
        assert!(hits["count"].as_u64().unwrap() >= 1);
        assert_eq!(hits["results"][0]["layer"], "atom");
    }

    #[test]
    fn memory_save_get_and_reindex() {
        let m = MemoryRuntime::new(mem());
        let saved = m
            .memory_save(&json!({ "content": "第一行\n第二行\n第三行", "topic": "notes" }))
            .unwrap();
        let id = saved["node"]["id"].as_str().unwrap();
        let got = m.memory_get(&json!({ "path": id, "start": 1, "lines": 1 })).unwrap();
        assert_eq!(got["content"], "第二行");
        m.reindex(&json!({})).unwrap();
        let hits = m.memory.recall("第二行", 5).unwrap();
        assert!(!hits.is_empty());
    }

    #[test]
    fn supersede_atom_preserves_history() {
        let m = mem();
        let mk = |id: &str, assertion: &str| AtomCard {
            id: id.into(),
            entity_id: "e1".into(),
            candidate_id: "c1".into(),
            raw_event_ids: vec![],
            assertion: assertion.into(),
            verbatim_quote: String::new(),
            quote_event_id: String::new(),
            search_terms: vec![],
            occurred_at: now_utc(),
            confidence: "high".into(),
            importance: "high".into(),
            created_at: now_utc(),
            superseded_by: None,
            deprecated_at: None,
        };
        m.add_atom(mk("a1", "旧事实")).unwrap();
        m.supersede_atom("a1", mk("a2", "新事实")).unwrap();
        let old = m.get_atom("a1").unwrap().unwrap();
        assert_eq!(old.superseded_by.as_deref(), Some("a2"));
        assert!(old.deprecated_at.is_some());
        assert_eq!(m.list_atoms(None, false, 10).unwrap().len(), 1);
        assert_eq!(m.list_atoms(None, true, 10).unwrap().len(), 2);
    }

    #[test]
    fn entity_alias_and_page_dirty_flow() {
        let m = mem();
        let eid = Memory::deterministic_id("entity:小丽");
        m.add_entity(Entity {
            id: eid.clone(),
            entity_type: "Person".into(),
            canonical_name: "小丽".into(),
            aliases: vec!["丽丽".into()],
            atom_count: 0,
            last_promoted_at: None,
            created_at: now_utc(),
        })
        .unwrap();
        m.add_alias(Alias {
            alias: "丽丽".into(),
            entity_id: eid.clone(),
            entity_type: "Person".into(),
            created_by: "user".into(),
            created_at: now_utc(),
        })
        .unwrap();
        assert_eq!(
            m.find_entity_by_alias("丽丽").unwrap().unwrap().id,
            eid
        );
        assert_eq!(
            m.find_entity_by_name("小丽").unwrap().unwrap().id,
            eid
        );

        let page = EntityPage {
            id: Memory::new_id(),
            entity_id: eid.clone(),
            summary_markdown: "# 小丽\n\n用户的妻子".into(),
            headline: "用户的妻子".into(),
            topics: vec!["family".into()],
            dirty: true,
            regen_attempt_count: 0,
            summary_version: 1,
            mutation_version: 0,
            last_regen_at: None,
            last_user_edit_at: None,
            created_at: now_utc(),
            updated_at: now_utc(),
        };
        m.upsert_entity_page(page).unwrap();
        let got = m.get_entity_page(&eid).unwrap().unwrap();
        assert!(got.dirty);
        assert_eq!(got.headline, "用户的妻子");
    }

    #[test]
    fn episodes_digests_and_journal() {
        let m = mem();
        let ep = Episode {
            id: "ep-1".into(),
            raw_event_ids: vec!["raw-x".into()],
            occurred_at: now_utc(),
            summary: "用户和家人吵架".into(),
            verbatim_quote: "今天和妻子吵架了".into(),
            quote_event_id: "raw-x".into(),
            emotion: "sad".into(),
            intensity: 3,
            people: vec!["妻子".into()],
            topics: vec!["family".into()],
            extractor_version: "1.0.9".into(),
            session_id: None,
            digest_ids: vec![],
            created_at: now_utc(),
        };
        m.add_episodes(&[ep]).unwrap();
        let hits = m.recall("吵架", 5).unwrap();
        assert!(hits.iter().any(|h| h.layer == "episode"));

        m.append_journal(JournalEntry {
            id: Memory::new_id(),
            timestamp: now_utc(),
            action: "promote".into(),
            actor: "auto".into(),
            target_entity_id: None,
            target_atom_id: None,
            target_candidate_id: None,
            before: None,
            after: None,
            note: "unit test".into(),
        })
        .unwrap();
        assert_eq!(m.list_journal(10).unwrap().len(), 1);
    }

    #[test]
    fn official_v2_schema_compatibility() {
        // Verify hm_cjk_seg output matches official segment_cjk on known inputs.
        assert_eq!(segment_cjk(Some("部署方案")).as_deref(), Some(" 部  署  方  案 "));
        assert_eq!(segment_cjk(Some("hello world")).as_deref(), Some("hello world"));
        assert_eq!(segment_cjk(None), None);
        assert_eq!(sanitize_fts_query("小丽"), "\" 小  丽 \"");
    }
}
