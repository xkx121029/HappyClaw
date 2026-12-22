//! Supervisor behaviour against the reference sidecar
//! (`python/hc_sidecar_reference.py`).
//!
//! These tests spawn a real child process, so they are skipped when no Python
//! interpreter is available. Point `HAPPYCLAW_TEST_PYTHON` at a specific
//! interpreter to pin the executable.

use std::path::PathBuf;
use std::time::Duration;

use futures::StreamExt;
use hc_sidecar::supervisor::Supervisor;
use hc_sidecar::{
    SidecarConfig, SidecarFrame, ERROR_CANCELLED, ERROR_PROTOCOL, ERROR_TIMEOUT, ERROR_UNAVAILABLE,
};

fn interpreter() -> Option<String> {
    if let Ok(explicit) = std::env::var("HAPPYCLAW_TEST_PYTHON") {
        if !explicit.trim().is_empty() {
            return Some(explicit);
        }
    }
    for candidate in ["python", "python3", "py"] {
        let ok = std::process::Command::new(candidate)
            .arg("--version")
            .output()
            .map(|output| output.status.success())
            .unwrap_or(false);
        if ok {
            return Some(candidate.to_string());
        }
    }
    None
}

fn script() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../python/hc_sidecar_reference.py")
        .canonicalize()
        .unwrap_or_else(|_| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../python/hc_sidecar_reference.py")
        })
}

fn config(mode: &str, python: &str) -> SidecarConfig {
    SidecarConfig {
        program: python.to_string(),
        args: vec![
            script().to_string_lossy().to_string(),
            "--mode".into(),
            mode.into(),
        ],
        handshake_timeout: Duration::from_secs(10),
        request_timeout: Duration::from_secs(5),
        max_line_bytes: 1024 * 1024,
        max_attempts: 5,
        queue_capacity: 16,
    }
}

fn request(id: &str, text: &str, deadline_ms: Option<u64>) -> SidecarFrame {
    SidecarFrame::Request {
        id: id.to_string(),
        agent_id: "agent-1".into(),
        thread_id: Some("thread-1".into()),
        text: text.to_string(),
        conversation: Vec::new(),
        tools: Vec::new(),
        model: None,
        deadline_ms,
    }
}

/// Drain a turn into (text, saw_terminal_response).
async fn drain(
    stream: hc_sidecar::FrameStream,
) -> Result<(String, bool), hc_sidecar::SidecarError> {
    let mut stream = stream;
    let mut text = String::new();
    let mut finished = false;
    while let Some(item) = stream.next().await {
        match item? {
            SidecarFrame::Chunk {
                delta: Some(delta), ..
            } => text.push_str(&delta),
            SidecarFrame::Response { .. } => finished = true,
            _ => {}
        }
    }
    Ok((text, finished))
}

#[tokio::test]
async fn streams_text_in_order_then_finishes() {
    let Some(python) = interpreter() else {
        eprintln!("skipping: no python interpreter");
        return;
    };
    let supervisor = Supervisor::new(config("echo", &python));
    let stream = supervisor
        .start_turn(request("r1", "你好，世界", None))
        .await
        .expect("turn starts");
    let (text, finished) = drain(stream).await.expect("turn completes");
    assert_eq!(text, "你好，世界");
    assert!(finished, "terminal response frame missing");
    assert!(supervisor.is_warm().await);
    supervisor.shutdown().await;
    assert!(!supervisor.is_warm().await);
}

#[tokio::test]
async fn two_turns_on_one_warm_process() {
    let Some(python) = interpreter() else {
        eprintln!("skipping: no python interpreter");
        return;
    };
    let supervisor = Supervisor::new(config("echo", &python));
    let first = supervisor
        .start_turn(request("r1", "abcd", None))
        .await
        .expect("first");
    // A second turn is admitted while the first is still streaming.
    let second = supervisor
        .start_turn(request("r2", "wxyz", None))
        .await
        .expect("second");
    let (text_a, _) = drain(first).await.expect("first completes");
    let (text_b, _) = drain(second).await.expect("second completes");
    assert_eq!(text_a, "abcd");
    assert_eq!(text_b, "wxyz");
    supervisor.shutdown().await;
}

#[tokio::test]
async fn non_monotonic_seq_is_a_protocol_error() {
    let Some(python) = interpreter() else {
        eprintln!("skipping: no python interpreter");
        return;
    };
    let supervisor = Supervisor::new(config("bad-seq", &python));
    let stream = supervisor
        .start_turn(request("r1", "abc", None))
        .await
        .expect("turn starts");
    let err = drain(stream).await.expect_err("must fail");
    assert_eq!(err.code, ERROR_PROTOCOL, "{err}");
}

#[tokio::test]
async fn garbage_line_is_a_protocol_error() {
    let Some(python) = interpreter() else {
        eprintln!("skipping: no python interpreter");
        return;
    };
    let supervisor = Supervisor::new(config("garbage", &python));
    let stream = supervisor
        .start_turn(request("r1", "abc", None))
        .await
        .expect("turn starts");
    let err = drain(stream).await.expect_err("must fail");
    assert_eq!(err.code, ERROR_PROTOCOL, "{err}");
}

#[tokio::test]
async fn provider_error_code_is_forwarded() {
    let Some(python) = interpreter() else {
        eprintln!("skipping: no python interpreter");
        return;
    };
    let supervisor = Supervisor::new(config("fail", &python));
    let stream = supervisor
        .start_turn(request("r1", "abc", None))
        .await
        .expect("turn starts");
    let err = drain(stream).await.expect_err("must fail");
    assert_eq!(err.code, "PROVIDER_AUTH", "{err}");
    supervisor.shutdown().await;
}

#[tokio::test]
async fn per_turn_deadline_produces_a_timeout() {
    let Some(python) = interpreter() else {
        eprintln!("skipping: no python interpreter");
        return;
    };
    let supervisor = Supervisor::new(config("silent", &python));
    let stream = supervisor
        .start_turn(request("r1", "abc", Some(200)))
        .await
        .expect("turn starts");
    let err = drain(stream).await.expect_err("must time out");
    assert_eq!(err.code, ERROR_TIMEOUT, "{err}");
    // Timing out one turn must not kill the process.
    assert!(supervisor.is_warm().await);
    supervisor.shutdown().await;
}

#[tokio::test]
async fn cancel_yields_cancelled() {
    let Some(python) = interpreter() else {
        eprintln!("skipping: no python interpreter");
        return;
    };
    let supervisor = std::sync::Arc::new(Supervisor::new(config("silent", &python)));
    let stream = supervisor
        .start_turn(request("r1", "abc", None))
        .await
        .expect("turn starts");

    let canceller = {
        let supervisor = supervisor.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(120)).await;
            supervisor.cancel("r1", Some("user")).await;
        })
    };
    let err = drain(stream).await.expect_err("must be cancelled");
    assert_eq!(err.code, ERROR_CANCELLED, "{err}");
    canceller.await.expect("canceller");
    supervisor.shutdown().await;
}

#[tokio::test]
async fn handshake_timeout_is_unavailable() {
    let Some(python) = interpreter() else {
        eprintln!("skipping: no python interpreter");
        return;
    };
    let mut cfg = config("never-ready", &python);
    cfg.handshake_timeout = Duration::from_millis(300);
    cfg.max_attempts = 1;
    let supervisor = Supervisor::new(cfg);
    let err = match supervisor.start_turn(request("r1", "abc", None)).await {
        Ok(_) => panic!("handshake must time out"),
        Err(err) => err,
    };
    assert_eq!(err.code, ERROR_UNAVAILABLE, "{err}");
    assert!(!supervisor.is_warm().await);
}

#[tokio::test]
async fn crash_mid_turn_then_restart_recovers() {
    let Some(python) = interpreter() else {
        eprintln!("skipping: no python interpreter");
        return;
    };
    let mut cfg = config("slow", &python);
    cfg.request_timeout = Duration::from_secs(5);
    let supervisor = std::sync::Arc::new(Supervisor::new(cfg));

    let stream = supervisor
        .start_turn(request("r1", "abcdefghijklmnopqrstuvwxyz", None))
        .await
        .expect("turn starts");

    let killer = {
        let supervisor = supervisor.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(150)).await;
            supervisor.kill().await;
        })
    };
    let err = drain(stream).await.expect_err("in-flight turn must fail");
    assert_eq!(err.code, ERROR_UNAVAILABLE, "{err}");
    killer.await.expect("killer");

    // The host survives and the next turn works on a fresh process.
    let stream = supervisor
        .start_turn(request("r2", "ok", None))
        .await
        .expect("restart");
    let (text, _) = drain(stream).await.expect("recovered turn");
    assert_eq!(text, "ok");
    supervisor.shutdown().await;
}

#[tokio::test]
async fn health_probe_uses_the_health_flag() {
    let Some(python) = interpreter() else {
        eprintln!("skipping: no python interpreter");
        return;
    };
    let supervisor = Supervisor::new(config("echo", &python));
    supervisor.probe().await.expect("probe succeeds");
}
