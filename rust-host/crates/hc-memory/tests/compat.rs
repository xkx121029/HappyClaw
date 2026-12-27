//! Wire-compatibility proof: open the database fixture created by the official
//! Python `happyclaw_memory.SqliteMemoryBackend` (v1.0.9) and read/recall/mutate it.
//!
//! The fixture (`tests/fixtures/official-happyclaw-memory-1.0.9.sqlite`) was written
//! by running the official package against a temp SQLite file:
//!
//! ```python
//! b = SqliteMemoryBackend("agent_default", path)
//! b.save_raw(RawEvent(id="off-raw-1", content="我妻子叫小丽", ...))
//! b.save_atom(AtomCard(id="off-atom-1", assertion="用户的妻子叫小丽", ...))
//! b.save_node(MemoryNode(id="off-node-1", content="小丽喜欢喝茶", ...))
//! ```
//!
//! Committing the fixture keeps this proof running on any machine (no Python
//! runtime, no network): the Rust backend must read the official rows, recall
//! them through the CJK-aware FTS indexes, and write back into the same file.

use std::path::PathBuf;

use hc_memory::Memory;

const FIXTURE: &str = "fixtures/official-happyclaw-memory-1.0.9.sqlite";

fn fixture_copy() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("official.sqlite");
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join(FIXTURE);
    std::fs::copy(&source, &path).expect("copy fixture");
    (dir, path)
}

#[test]
fn reads_official_python_database() {
    let (_dir, db) = fixture_copy();
    let m = Memory::open(&db, "agent_default").unwrap();
    let stats = m.stats().unwrap();
    assert_eq!(stats["raw_events"], 1, "stats={stats}");
    assert_eq!(stats["atoms"], 1, "stats={stats}");
    assert_eq!(stats["memory_nodes"], 1, "stats={stats}");

    assert_eq!(m.get_raw("off-raw-1").unwrap().unwrap().content, "我妻子叫小丽");
    assert_eq!(m.get_atom("off-atom-1").unwrap().unwrap().assertion, "用户的妻子叫小丽");
    assert_eq!(m.get_node("off-node-1").unwrap().unwrap().content, "小丽喜欢喝茶");

    // FTS recall works on official-indexed data (CJK segmentation compatible).
    let hits = m.recall("小丽", 10).unwrap();
    assert!(hits.iter().any(|h| h.id == "off-atom-1"), "hits={hits:?}");
    assert!(hits.iter().any(|h| h.id == "off-node-1"), "hits={hits:?}");

    // Rust can write back into the official DB.
    m.set_meta("written_by_rust", "true").unwrap();
    assert_eq!(m.get_meta("written_by_rust").unwrap().as_deref(), Some("true"));
}

#[test]
fn rust_writes_are_visible_to_a_second_opener() {
    // A second connection (as the Python sidecar would open) must see rows the
    // Rust backend wrote, and the official FTS triggers must stay in sync.
    let (_dir, db) = fixture_copy();
    let m = Memory::open(&db, "agent_default").unwrap();
    m.add_raw(hc_memory::RawEvent {
        id: "rust-raw-1".into(),
        host: "rust-host".into(),
        session_id: Some("s-rust".into()),
        thread_id: None,
        user: None,
        timestamp: hc_memory::now_utc(),
        event_type: "assistant_message".into(),
        content: "明天下午三点开会".into(),
        payload: Default::default(),
    })
    .unwrap();

    let reopened = Memory::open(&db, "agent_default").unwrap();
    assert_eq!(reopened.get_raw("rust-raw-1").unwrap().unwrap().content, "明天下午三点开会");
    let hits = reopened.recall("开会", 10).unwrap();
    assert!(hits.iter().any(|h| h.id == "rust-raw-1"), "hits={hits:?}");
}
