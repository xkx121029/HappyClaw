//! Process supervision for the Python sidecar.
//!
//! One warm process per host. The host owns `stdin`, `stdout` and `stderr`:
//!
//! * a **writer task** drains an `mpsc` queue into `stdin` (one line + `\n`);
//! * a **reader task** parses `stdout` line by line and routes each frame to the
//!   channel registered for its `id`;
//! * a **stderr task** forwards human logs to `tracing` so a chatty sidecar can
//!   never fill the pipe and deadlock.
//!
//! # Backpressure
//!
//! Each turn gets a bounded channel ([`SidecarConfig::queue_capacity`]). When the
//! consumer is slow the channel fills, the reader task stops awaiting
//! `tx.send`, `stdout` is no longer drained, and the sidecar blocks in `write()`.
//! Memory stays bounded on both sides; nothing is buffered without limit.
//!
//! # Failure handling
//!
//! * process fails to start / handshake times out → `SIDECAR_UNAVAILABLE`;
//! * malformed line, unknown frame, non-monotonic `seq` → `SIDECAR_PROTOCOL_ERROR`
//!   and the process is killed (its state is untrustworthy);
//! * no frame within the deadline → `SIDECAR_TIMEOUT` for that turn only;
//! * host-issued cancel → `CANCELLED` for that turn, the process stays warm;
//! * the process exits mid-turn → every pending turn gets `SIDECAR_UNAVAILABLE`,
//!   the next turn respawns with exponential backoff.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures::stream::{BoxStream, StreamExt};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, Mutex};
use tracing::{debug, info, warn};

use crate::frames::{self, SidecarFailure, SidecarFrame, READY_ID};

pub const ERROR_UNAVAILABLE: &str = "SIDECAR_UNAVAILABLE";
pub const ERROR_PROTOCOL: &str = "SIDECAR_PROTOCOL_ERROR";
pub const ERROR_TIMEOUT: &str = "SIDECAR_TIMEOUT";
pub const ERROR_CANCELLED: &str = "CANCELLED";

/// Environment variable holding the sidecar command line.
pub const SIDECAR_CMD_ENV: &str = "HAPPYCLAW_SIDECAR_CMD";
const DEFAULT_COMMAND: &str = "python -m happyclaw.infra.sidecar";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidecarError {
    /// Stable code forwarded to the client (`SIDECAR_UNAVAILABLE`, `PROVIDER_*`, …).
    pub code: String,
    pub message: String,
}

impl SidecarError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        SidecarError {
            code: code.into(),
            message: message.into(),
        }
    }

    pub fn unavailable(message: impl Into<String>) -> Self {
        SidecarError::new(ERROR_UNAVAILABLE, message)
    }

    pub fn protocol(message: impl Into<String>) -> Self {
        SidecarError::new(ERROR_PROTOCOL, message)
    }

    pub fn timeout(message: impl Into<String>) -> Self {
        SidecarError::new(ERROR_TIMEOUT, message)
    }

    pub fn cancelled() -> Self {
        SidecarError::new(ERROR_CANCELLED, "turn cancelled by the host or the user")
    }

    fn from_failure(failure: &SidecarFailure) -> Self {
        // `PROVIDER_*` and every other harness code travel verbatim; only the
        // message is rewritten when the sidecar omitted it.
        let message = if failure.message.trim().is_empty() {
            format!("sidecar reported {}", failure.code)
        } else {
            failure.message.clone()
        };
        SidecarError::new(failure.code.clone(), message)
    }
}

impl std::fmt::Display for SidecarError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for SidecarError {}

/// Bounded stream of protocol frames for one turn.
pub type FrameStream = BoxStream<'static, Result<SidecarFrame, SidecarError>>;

#[derive(Debug, Clone)]
pub struct SidecarConfig {
    pub program: String,
    pub args: Vec<String>,
    pub handshake_timeout: Duration,
    pub request_timeout: Duration,
    /// Largest accepted `stdout` line. A longer line is a protocol error.
    pub max_line_bytes: usize,
    pub max_attempts: u32,
    pub queue_capacity: usize,
}

impl Default for SidecarConfig {
    fn default() -> Self {
        SidecarConfig {
            program: "python".to_string(),
            args: vec!["-m".into(), "happyclaw.infra.sidecar".into()],
            handshake_timeout: Duration::from_secs(30),
            request_timeout: Duration::from_secs(120),
            max_line_bytes: 1024 * 1024,
            max_attempts: 5,
            queue_capacity: 64,
        }
    }
}

impl SidecarConfig {
    /// Build from `HAPPYCLAW_SIDECAR_CMD` (a whole command line, split on spaces).
    pub fn from_env() -> Self {
        let raw = std::env::var(SIDECAR_CMD_ENV)
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| DEFAULT_COMMAND.to_string());
        let mut parts = raw.split_whitespace();
        let program = parts.next().unwrap_or("python").to_string();
        let args = parts.map(str::to_string).collect();
        SidecarConfig {
            program,
            args,
            ..SidecarConfig::default()
        }
    }

    pub fn with_command(mut self, program: impl Into<String>, args: Vec<String>) -> Self {
        self.program = program.into();
        self.args = args;
        self
    }

    pub fn command_line(&self) -> String {
        if self.args.is_empty() {
            self.program.clone()
        } else {
            format!("{} {}", self.program, self.args.join(" "))
        }
    }
}

type Route = mpsc::Sender<Result<SidecarFrame, SidecarError>>;

struct WarmProcess {
    pid: u32,
    stdin_tx: mpsc::Sender<String>,
    routes: Arc<Mutex<HashMap<String, Route>>>,
    child: Mutex<Child>,
    alive: Arc<AtomicBool>,
}

impl WarmProcess {
    async fn kill(&self) {
        self.alive.store(false, Ordering::SeqCst);
        let mut child = self.child.lock().await;
        let _ = child.kill().await;
        let _ = child.wait().await;
    }
}

/// The sidecar supervisor. Cheap to wrap in `Arc` and share across handlers.
pub struct Supervisor {
    config: SidecarConfig,
    process: Mutex<Option<Arc<WarmProcess>>>,
    consecutive_failures: AtomicU32,
}

impl Supervisor {
    pub fn new(config: SidecarConfig) -> Self {
        Supervisor {
            config,
            process: Mutex::new(None),
            consecutive_failures: AtomicU32::new(0),
        }
    }

    pub fn config(&self) -> &SidecarConfig {
        &self.config
    }

    pub async fn is_warm(&self) -> bool {
        let guard = self.process.lock().await;
        guard
            .as_ref()
            .is_some_and(|process| process.alive.load(Ordering::SeqCst))
    }

    pub async fn pid(&self) -> Option<u32> {
        let guard = self.process.lock().await;
        guard.as_ref().map(|process| process.pid)
    }

    /// Start a turn and return its frame stream.
    ///
    /// The request must be a [`SidecarFrame::Request`]; anything else is a caller
    /// bug and is rejected as a protocol error.
    pub async fn start_turn(&self, request: SidecarFrame) -> Result<FrameStream, SidecarError> {
        let id = match &request {
            SidecarFrame::Request { id, .. } => id.clone(),
            other => {
                return Err(SidecarError::protocol(format!(
                    "start_turn expects a request frame, got {}",
                    frame_type(other)
                )))
            }
        };
        let warm = self.ensure_warm().await?;
        let (tx, rx) = mpsc::channel(self.config.queue_capacity);
        warm.routes.lock().await.insert(id.clone(), tx);

        let line = request
            .to_line()
            .map_err(|err| SidecarError::protocol(format!("cannot encode request frame: {err}")))?;
        if warm.stdin_tx.send(line).await.is_err() {
            warm.kill().await;
            return Err(SidecarError::unavailable(
                "sidecar stdin closed before the turn started",
            ));
        }

        let deadline = deadline_of(&request).unwrap_or(self.config.request_timeout);
        Ok(supervisor_stream(
            rx,
            RouteGuard {
                routes: warm.routes.clone(),
                id: id.clone(),
            },
            deadline,
            id,
        ))
    }

    /// Write one frame to a warm sidecar without opening a new route.
    ///
    /// This is the HITL reply path: the resume answer goes back with
    /// `id = approval_id` onto the turn that is already paused, so its
    /// remaining chunks keep arriving on the original stream.
    pub async fn send_frame(&self, frame: SidecarFrame) -> Result<(), SidecarError> {
        let warm = self.ensure_warm().await?;
        let line = frame
            .to_line()
            .map_err(|err| SidecarError::protocol(format!("cannot encode frame: {err}")))?;
        if warm.stdin_tx.send(line).await.is_err() {
            warm.kill().await;
            return Err(SidecarError::unavailable("sidecar stdin closed"));
        }
        Ok(())
    }

    /// Best-effort cancel of one in-flight turn.
    pub async fn cancel(&self, id: &str, reason: Option<&str>) {
        let warm = {
            let guard = self.process.lock().await;
            guard.as_ref().cloned()
        };
        let Some(warm) = warm else { return };
        // Fail the local stream immediately; the sidecar notification is advisory.
        if let Some(route) = warm.routes.lock().await.remove(id) {
            let _ = route.send(Err(SidecarError::cancelled())).await;
        }
        let frame = SidecarFrame::Cancel {
            id: id.to_string(),
            reason: reason.map(str::to_string),
        };
        if let Ok(line) = frame.to_line() {
            let _ = warm.stdin_tx.send(line).await;
        }
    }

    /// `hc doctor` probe: run `… --health`, require exit code 0 within 5 s.
    pub async fn probe(&self) -> Result<(), SidecarError> {
        let mut command = Command::new(&self.config.program);
        command
            .args(&self.config.args)
            .arg("--health")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = command
            .spawn()
            .map_err(|err| SidecarError::unavailable(format!("cannot spawn sidecar: {err}")))?;
        match tokio::time::timeout(Duration::from_secs(5), child.wait()).await {
            Ok(Ok(status)) if status.success() => Ok(()),
            Ok(Ok(status)) => Err(SidecarError::unavailable(format!(
                "sidecar health probe exited with {status}"
            ))),
            Ok(Err(err)) => Err(SidecarError::unavailable(format!(
                "sidecar health probe failed: {err}"
            ))),
            Err(_) => {
                let _ = child.kill().await;
                Err(SidecarError::unavailable("sidecar health probe timed out"))
            }
        }
    }

    /// Stop the warm process (graceful shutdown). The next turn respawns.
    pub async fn shutdown(&self) {
        let warm = {
            let mut guard = self.process.lock().await;
            guard.take()
        };
        if let Some(warm) = warm {
            warm.kill().await;
            info!(pid = warm.pid, "sidecar stopped");
        }
    }

    /// Kill the warm process without clearing it — used by crash-injection tests
    /// and by operators who want to force a restart on the next turn.
    pub async fn kill(&self) {
        let warm = {
            let guard = self.process.lock().await;
            guard.as_ref().cloned()
        };
        if let Some(warm) = warm {
            warn!(pid = warm.pid, "killing sidecar process");
            warm.kill().await;
        }
    }

    async fn ensure_warm(&self) -> Result<Arc<WarmProcess>, SidecarError> {
        {
            let guard = self.process.lock().await;
            if let Some(process) = guard.as_ref() {
                if process.alive.load(Ordering::SeqCst) {
                    return Ok(process.clone());
                }
            }
        }

        let failures = self.consecutive_failures.load(Ordering::SeqCst);
        if failures >= self.config.max_attempts {
            return Err(SidecarError::unavailable(format!(
                "sidecar unavailable after {failures} consecutive failed starts; \
                 run `hc doctor` and check {}",
                SIDEKAR_CMD_HINT
            )));
        }
        if failures > 0 {
            let backoff = backoff_for(failures);
            warn!(
                failures,
                backoff_ms = backoff.as_millis() as u64,
                "sidecar restart backoff"
            );
            tokio::time::sleep(backoff).await;
        }

        let mut guard = self.process.lock().await;
        // Another task may have raced us into a warm process.
        if let Some(process) = guard.as_ref() {
            if process.alive.load(Ordering::SeqCst) {
                return Ok(process.clone());
            }
        }
        match spawn_warm(&self.config).await {
            Ok(process) => {
                self.consecutive_failures.store(0, Ordering::SeqCst);
                info!(pid = process.pid, "sidecar ready");
                *guard = Some(process.clone());
                Ok(process)
            }
            Err(err) => {
                self.consecutive_failures.fetch_add(1, Ordering::SeqCst);
                Err(err)
            }
        }
    }
}

const SIDEKAR_CMD_HINT: &str = SIDECAR_CMD_ENV;

/// 1 s → 30 s, doubling per consecutive failure.
fn backoff_for(failures: u32) -> Duration {
    let millis = 1000u64.saturating_mul(1u64 << failures.min(5));
    Duration::from_millis(millis.min(30_000))
}

fn frame_type(frame: &SidecarFrame) -> &'static str {
    match frame {
        SidecarFrame::Request { .. } => "request",
        SidecarFrame::Response { .. } => "response",
        SidecarFrame::Chunk { .. } => "chunk",
        SidecarFrame::Cancel { .. } => "cancel",
    }
}

fn deadline_of(request: &SidecarFrame) -> Option<Duration> {
    match request {
        SidecarFrame::Request { deadline_ms, .. } => deadline_ms.map(Duration::from_millis),
        _ => None,
    }
}

struct RouteGuard {
    routes: Arc<Mutex<HashMap<String, Route>>>,
    id: String,
}

impl Drop for RouteGuard {
    fn drop(&mut self) {
        let routes = self.routes.clone();
        let id = std::mem::take(&mut self.id);
        if id.is_empty() {
            return;
        }
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                routes.lock().await.remove(&id);
            });
        }
    }
}

fn supervisor_stream(
    rx: mpsc::Receiver<Result<SidecarFrame, SidecarError>>,
    guard: RouteGuard,
    deadline: Duration,
    request_id: String,
) -> FrameStream {
    struct State {
        rx: mpsc::Receiver<Result<SidecarFrame, SidecarError>>,
        /// Dropped together with the stream: removes the routing entry.
        _guard: RouteGuard,
        deadline: Duration,
        request_id: String,
        expected_seq: u64,
        finished: bool,
    }
    let state = State {
        rx,
        _guard: guard,
        deadline,
        request_id,
        expected_seq: 0,
        finished: false,
    };

    futures::stream::unfold(state, |mut state| async move {
        loop {
            if state.finished {
                return None;
            }
            let next = tokio::time::timeout(state.deadline, state.rx.recv()).await;
            match next {
                Err(_) => {
                    state.finished = true;
                    return Some((
                        Err(SidecarError::timeout(format!(
                            "no frame for {} ms",
                            state.deadline.as_millis()
                        ))),
                        state,
                    ));
                }
                Ok(None) => {
                    state.finished = true;
                    return Some((
                        Err(SidecarError::unavailable(
                            "sidecar closed the turn stream without a terminal frame",
                        )),
                        state,
                    ));
                }
                Ok(Some(Err(err))) => {
                    state.finished = true;
                    return Some((Err(err), state));
                }
                Ok(Some(Ok(frame))) => match frame {
                    SidecarFrame::Chunk { seq, .. } => {
                        if seq != state.expected_seq {
                            state.finished = true;
                            return Some((
                                Err(SidecarError::protocol(format!(
                                    "non-monotonic seq for {}: expected {}, got {seq}",
                                    state.request_id, state.expected_seq
                                ))),
                                state,
                            ));
                        }
                        state.expected_seq += 1;
                        return Some((Ok(frame), state));
                    }
                    SidecarFrame::Response {
                        ok,
                        phase,
                        ref error,
                        ..
                    } => {
                        use crate::frames::ResponsePhase;
                        if phase == ResponsePhase::Started {
                            if !ok {
                                state.finished = true;
                                let err = error
                                    .as_ref()
                                    .map(SidecarError::from_failure)
                                    .unwrap_or_else(|| {
                                        SidecarError::unavailable("sidecar rejected the turn")
                                    });
                                return Some((Err(err), state));
                            }
                            continue;
                        }
                        state.finished = true;
                        if ok {
                            return Some((Ok(frame), state));
                        }
                        let err = error
                            .as_ref()
                            .map(SidecarError::from_failure)
                            .unwrap_or_else(|| {
                                SidecarError::unavailable("sidecar finished with an error")
                            });
                        return Some((Err(err), state));
                    }
                    // Cancel/host-bound frames are not part of a turn stream.
                    _ => continue,
                },
            }
        }
    })
    .map(move |item| item)
    .boxed()
}

async fn spawn_warm(config: &SidecarConfig) -> Result<Arc<WarmProcess>, SidecarError> {
    let mut command = Command::new(&config.program);
    command
        .args(&config.args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = command.spawn().map_err(|err| {
        SidecarError::unavailable(format!("cannot spawn `{}`: {err}", config.command_line()))
    })?;
    let pid = child.id().unwrap_or(0);

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| SidecarError::unavailable("sidecar stdout was not captured"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| SidecarError::unavailable("sidecar stderr was not captured"))?;
    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| SidecarError::unavailable("sidecar stdin was not captured"))?;

    let mut reader = BufReader::new(stdout);
    match tokio::time::timeout(config.handshake_timeout, read_ready(&mut reader)).await {
        Ok(Ok(())) => {}
        Ok(Err(err)) => {
            let _ = child.kill().await;
            return Err(err);
        }
        Err(_) => {
            let _ = child.kill().await;
            return Err(SidecarError::unavailable(format!(
                "sidecar did not report ready within {} ms",
                config.handshake_timeout.as_millis()
            )));
        }
    }

    let routes: Arc<Mutex<HashMap<String, Route>>> = Arc::new(Mutex::new(HashMap::new()));
    let alive = Arc::new(AtomicBool::new(true));
    let (stdin_tx, stdin_rx) = mpsc::channel::<String>(config.queue_capacity);

    tokio::spawn(pump_stdin(stdin, stdin_rx));
    tokio::spawn(pump_stdout(
        reader,
        routes.clone(),
        alive.clone(),
        config.max_line_bytes,
    ));
    tokio::spawn(pump_stderr(BufReader::new(stderr), pid));

    Ok(Arc::new(WarmProcess {
        pid,
        stdin_tx,
        routes,
        child: Mutex::new(child),
        alive,
    }))
}

async fn read_ready(
    reader: &mut BufReader<tokio::process::ChildStdout>,
) -> Result<(), SidecarError> {
    let mut line = String::new();
    loop {
        line.clear();
        let read = reader.read_line(&mut line).await.map_err(|err| {
            SidecarError::unavailable(format!("cannot read sidecar handshake: {err}"))
        })?;
        if read == 0 {
            return Err(SidecarError::unavailable(
                "sidecar exited before reporting ready",
            ));
        }
        let trimmed = line.trim_end_matches(['\n', '\r']);
        if trimmed.trim().is_empty() {
            continue;
        }
        match frames::parse_line(trimmed) {
            Ok(frame) if frames::is_ready(&frame) => return Ok(()),
            Ok(frame) if frame.id() == READY_ID => continue,
            Ok(_) => continue,
            Err(err) => {
                return Err(SidecarError::protocol(format!(
                    "sidecar handshake line is not a frame: {err}"
                )))
            }
        }
    }
}

async fn pump_stdin(mut stdin: tokio::process::ChildStdin, mut rx: mpsc::Receiver<String>) {
    while let Some(line) = rx.recv().await {
        if stdin.write_all(line.as_bytes()).await.is_err() {
            break;
        }
        if stdin.write_all(b"\n").await.is_err() {
            break;
        }
        if stdin.flush().await.is_err() {
            break;
        }
    }
    let _ = stdin.shutdown().await;
}

async fn pump_stdout(
    mut reader: BufReader<tokio::process::ChildStdout>,
    routes: Arc<Mutex<HashMap<String, Route>>>,
    alive: Arc<AtomicBool>,
    max_line_bytes: usize,
) {
    let mut buffer = String::new();
    loop {
        buffer.clear();
        match reader.read_line(&mut buffer).await {
            Ok(0) => break,
            Ok(_) => {}
            Err(err) => {
                warn!(error = %err, "sidecar stdout read failed");
                break;
            }
        }
        if buffer.len() > max_line_bytes {
            fail_all(
                &routes,
                SidecarError::protocol(format!("sidecar line exceeded {max_line_bytes} bytes")),
            )
            .await;
            alive.store(false, Ordering::SeqCst);
            return;
        }
        let trimmed = buffer.trim_end_matches(['\n', '\r']);
        if trimmed.trim().is_empty() {
            continue;
        }
        let frame = match frames::parse_line(trimmed) {
            Ok(frame) => frame,
            Err(err) => {
                fail_all(
                    &routes,
                    SidecarError::protocol(format!("malformed sidecar line: {err}")),
                )
                .await;
                alive.store(false, Ordering::SeqCst);
                return;
            }
        };
        let id = frame.id().to_string();
        let route = routes.lock().await.get(&id).cloned();
        match route {
            Some(tx) => {
                // Bounded send: this is the backpressure point.
                if tx.send(Ok(frame)).await.is_err() {
                    routes.lock().await.remove(&id);
                }
            }
            None => debug!(id, "dropping frame for an unknown or finished request"),
        }
    }
    alive.store(false, Ordering::SeqCst);
    fail_all(&routes, SidecarError::unavailable("sidecar exited")).await;
}

async fn fail_all(routes: &Arc<Mutex<HashMap<String, Route>>>, error: SidecarError) {
    let pending: Vec<Route> = {
        let mut guard = routes.lock().await;
        guard.drain().map(|(_, route)| route).collect()
    };
    for route in pending {
        let _ = route.send(Err(error.clone())).await;
    }
}

async fn pump_stderr(reader: BufReader<tokio::process::ChildStderr>, pid: u32) {
    let mut lines = reader.lines();
    while let Ok(Some(line)) = lines.next_line().await {
        debug!(pid, sidecar = %line, "sidecar stderr");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_and_caps() {
        assert_eq!(backoff_for(1), Duration::from_millis(2_000));
        assert_eq!(backoff_for(2), Duration::from_millis(4_000));
        assert_eq!(backoff_for(5), Duration::from_millis(30_000));
        assert_eq!(backoff_for(9), Duration::from_millis(30_000));
    }

    #[test]
    fn config_comes_from_a_command_line_env() {
        let config = SidecarConfig::default().with_command("python3", vec!["s.py".into()]);
        assert_eq!(config.command_line(), "python3 s.py");
    }

    #[test]
    fn failures_keep_the_sidecar_code_verbatim() {
        let known = SidecarError::from_failure(&SidecarFailure {
            code: ERROR_TIMEOUT.to_string(),
            message: "slow".into(),
        });
        assert_eq!(known.code, ERROR_TIMEOUT);
        let forwarded = SidecarError::from_failure(&SidecarFailure {
            code: "PROVIDER_AUTH".to_string(),
            message: "bad key".into(),
        });
        assert_eq!(forwarded.code, "PROVIDER_AUTH");
        assert_eq!(forwarded.message, "bad key");
        let blank = SidecarError::from_failure(&SidecarFailure {
            code: "PROVIDER_BUSY".into(),
            message: "  ".into(),
        });
        assert!(blank.message.contains("PROVIDER_BUSY"));
    }
}
