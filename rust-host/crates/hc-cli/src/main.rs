//! `hc` — the HappyClaw Rust host.
//!
//! Commands:
//! * `run` — HTTP/WS host (migrates the database before it starts listening).
//! * `doctor` — home / database / schema / sidecar diagnostics.
//! * `db-migrate` — apply pending migrations and exit (no port is opened).
//! * `db-schema-diff` — compare two SQLite control planes (parity checks).
//!
//! The Python entry points stay untouched; this binary is an additional host.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use clap::{Parser, Subcommand};
use hc_api::{build_router, AppState};
use hc_core::{Config, PathLayout};
use hc_db::Db;
use hc_gateway::{EchoProcessor, SidecarProcessor};
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;

#[derive(Parser, Debug)]
#[command(name = "hc", version, about = "HappyClaw Rust host", long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Serve the HTTP API and the chat WebSocket.
    Run {
        /// Bind address override (default 127.0.0.1, or $HAPPYCLAW_BIND_HOST).
        #[arg(long)]
        host: Option<String>,
        /// Port override (default 8088, or $HAPPYCLAW_PORT).
        #[arg(long)]
        port: Option<u16>,
        /// Turn execution strategy: `sidecar` (the Python brain, NDJSON over
        /// stdio via `HAPPYCLAW_SIDECAR_CMD`), `native` (in-process Rust model
        /// client) or `echo` (in-process, no model).
        #[arg(long, default_value = "sidecar")]
        pipeline: String,
    },
    /// Print home / database / schema diagnostics.
    Doctor,
    /// Apply pending migrations and exit without listening.
    DbMigrate,
    /// Compare the schema of two SQLite databases.
    DbSchemaDiff {
        /// Reference database (for example one created by the Python migrator).
        left: PathBuf,
        /// Database to compare (for example one created by `hc db-migrate`).
        right: PathBuf,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Command::Run {
            host,
            port,
            pipeline,
        } => run_blocking(host, port, &pipeline),
        Command::Doctor => doctor(),
        Command::DbMigrate => db_migrate(),
        Command::DbSchemaDiff { left, right } => db_schema_diff(&left, &right),
    }
}

fn run_blocking(host: Option<String>, port: Option<u16>, pipeline: &str) -> ExitCode {
    let config = match Config::load() {
        Ok(config) => config.with_bind(host, port),
        Err(err) => {
            eprintln!("hc: {err}");
            return ExitCode::FAILURE;
        }
    };
    init_tracing(&config.log_level);

    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(err) => {
            eprintln!("hc: cannot start tokio runtime: {err}");
            return ExitCode::FAILURE;
        }
    };
    runtime.block_on(run(config, pipeline))
}

async fn run(config: Config, pipeline_kind: &str) -> ExitCode {
    // Rollback switch (M7): `HAPPYCLAW_HOST=python` means the operator wants the
    // original Python host. Refusing here keeps the two hosts from sharing one
    // home directory at the same time; the launcher script falls back when it
    // sees this exit.
    if let Ok(host) = std::env::var("HAPPYCLAW_HOST") {
        match host.trim().to_ascii_lowercase().as_str() {
            "" | "rust" => {}
            "python" => {
                error!(
                    "HAPPYCLAW_HOST=python requested; start the Python host instead \
                     (python -m happyclaw) — this binary refuses to run with that setting"
                );
                return ExitCode::from(3);
            }
            other => {
                error!(host = other, "HAPPYCLAW_HOST must be `python` or `rust`");
                return ExitCode::FAILURE;
            }
        }
    }
    // PostgreSQL is registered, not wired: fail loudly instead of silently
    // writing an sqlite file where the operator expected postgres.
    if let Ok(driver) = std::env::var("HAPPYCLAW_DATABASE_DRIVER") {
        let driver = driver.trim().to_ascii_lowercase();
        if !driver.is_empty() && driver != "sqlite" {
            error!(
                driver = %driver,
                "only the sqlite backend is wired in this host; PostgreSQL support is \
                 tracked as M7 follow-up (docs/rewrite-plan.md)"
            );
            return ExitCode::FAILURE;
        }
    }
    if let Ok(url) = std::env::var("HAPPYCLAW_DATABASE_URL") {
        if url.trim().starts_with("postgres") {
            error!(
                "postgres:// URLs are not wired in this host; set HAPPYCLAW_DATABASE_URL \
                 to a sqlite path or run the Python host"
            );
            return ExitCode::FAILURE;
        }
    }

    if let Err(err) = config.layout.ensure_root() {
        error!(path = %config.layout.root().display(), error = %err, "cannot create home");
        return ExitCode::FAILURE;
    }

    // Migrations run before the port is bound: a schema failure must never serve
    // traffic (`docs/rewrite-plan.md` §5.3 item 5).
    let opened = match Db::open_with_report(config.layout.db()) {
        Ok(opened) => opened,
        Err(err) => {
            error!(error = %err, "cannot open or migrate database");
            return ExitCode::FAILURE;
        }
    };
    let schema_version = opened.db.schema_version();
    let applied = opened.migration.applied.len();
    let db = Arc::new(opened.db);

    let (pipeline, pipeline_name): (Arc<dyn hc_gateway::TurnPipeline>, String) = match pipeline_kind
    {
        "sidecar" => {
            let processor = hc_gateway::SidecarProcessor::from_env();
            info!(command = %processor.command_line(), "turn pipeline: python sidecar");
            (Arc::new(processor), "sidecar".to_string())
        }
        "native" => {
            info!("turn pipeline: native rust kernel");
            (
                Arc::new(hc_native::NativeProcessor::new(db.clone())),
                "native".to_string(),
            )
        }
        "echo" | "" => (Arc::new(EchoProcessor::default()), "echo".to_string()),
        other => {
            eprintln!("hc: unknown --pipeline {other:?} (expected `echo`, `native` or `sidecar`)");
            return ExitCode::FAILURE;
        }
    };
    let state = match AppState::bootstrap(config.clone(), db, pipeline) {
        Ok(state) => state,
        Err(err) => {
            error!(error = %err, "cannot resolve the local owner");
            return ExitCode::FAILURE;
        }
    };
    info!(
        owner = %state.owner.username,
        owner_id = state.owner.id,
        "local owner resolved"
    );
    let app = build_router(state.clone());

    let addr = config.bind_addr();

    // HTTPS is opt-in through certificate material on disk: `<home>/ssl` (or
    // `HAPPYCLAW_TLS_CERT`/`HAPPYCLAW_TLS_KEY`). Let's Encrypt issuance stays in
    // the Python host (`api/routers/tls.py`); this listener only serves what has
    // already been issued, which covers certbot and reverse-proxy installs.
    // It runs before the plain listener so the port is claimed exactly once.
    if let Some(material) = hc_ops::certificate_pair(config.layout.root()) {
        info!(
            cert = %material.cert.display(),
            key = %material.key.display(),
            "serving https"
        );
        let socket: std::net::SocketAddr = match addr.parse() {
            Ok(socket) => socket,
            Err(err) => {
                error!(addr = %addr, error = %err, "invalid bind address");
                return ExitCode::FAILURE;
            }
        };
        let tls = match axum_server::tls_rustls::RustlsConfig::from_pem_file(
            &material.cert,
            &material.key,
        )
        .await
        {
            Ok(tls) => tls,
            Err(err) => {
                error!(error = %err, "cannot load TLS certificate");
                return ExitCode::FAILURE;
            }
        };
        let handle = axum_server::Handle::new();
        let shutdown = handle.clone();
        tokio::spawn(async move {
            shutdown_signal().await;
            shutdown.graceful_shutdown(Some(std::time::Duration::from_secs(5)));
        });
        let served = axum_server::bind_rustls(socket, tls)
            .handle(handle)
            .serve(app.into_make_service())
            .await;
        return match served {
            Ok(()) => {
                info!("server stopped");
                ExitCode::SUCCESS
            }
            Err(err) => {
                error!(error = %err, "server failed");
                ExitCode::FAILURE
            }
        };
    }

    let listener = match tokio::net::TcpListener::bind(&addr).await {
        Ok(listener) => listener,
        Err(err) => {
            error!(addr = %addr, error = %err, "cannot bind");
            return ExitCode::FAILURE;
        }
    };

    info!(
        version = hc_core::version(),
        home = %config.layout.root().display(),
        db = %config.layout.db().display(),
        schema_version,
        migrations_applied = applied,
        pipeline = %pipeline_name,
        addr = %addr,
        "happyclaw-rs listening"
    );

    let cron = spawn_cron_loop(state.clone());

    let served = axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await;
    cron.abort();
    match served {
        Ok(()) => {
            info!("server stopped");
            ExitCode::SUCCESS
        }
        Err(err) => {
            error!(error = %err, "server failed");
            ExitCode::FAILURE
        }
    }
}

async fn shutdown_signal() {
    if let Err(err) = tokio::signal::ctrl_c().await {
        warn!(error = %err, "ctrl-c handler unavailable");
    }
}

/// Cron loop: claim due jobs (`hc-cron`), run each as one agent turn through the
/// configured pipeline, then record the outcome.
///
/// Claiming is lease-based inside the database, so running two hosts against one
/// home cannot double-fire a job.
fn spawn_cron_loop(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let owner = format!("hc-{}", std::process::id());
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(30));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            ticker.tick().await;
            let now = hc_core::now_secs();
            let claimed = match hc_cron::tick(&state.db, &owner, now, 10) {
                Ok(claimed) => claimed,
                Err(err) => {
                    warn!(error = %err, "cron tick failed");
                    continue;
                }
            };
            for run in claimed {
                let turn = hc_gateway::UserTurn {
                    agent_id: run.job.agent_id.clone(),
                    thread_id: None,
                    text: run.job.prompt.clone(),
                };
                let outcome = hc_gateway::collect_text(state.pipeline.as_ref(), turn).await;
                let finished = hc_core::now_secs();
                let (status, error) = match &outcome {
                    Ok(_) => ("succeeded", None),
                    Err(err) => ("failed", Some(err.message.clone())),
                };
                info!(
                    cron_id = %run.job.cron_id,
                    run_id = %run.run_id,
                    status,
                    "cron run finished"
                );
                if let Err(err) =
                    hc_cron::complete(&state.db, &run, status, error.as_deref(), finished)
                {
                    warn!(cron_id = %run.job.cron_id, error = %err, "cannot record the cron run");
                }
            }
        }
    })
}

fn db_migrate() -> ExitCode {
    let layout = PathLayout::from_env();
    init_tracing("info");
    match Db::open_with_report(layout.db()) {
        Ok(opened) => {
            println!("home            {}", layout.root().display());
            println!("database        {}", layout.db().display());
            println!("schema_version  {}", opened.db.schema_version());
            println!("applied         {:?}", opened.migration.applied);
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("hc: migration failed: {err}");
            ExitCode::FAILURE
        }
    }
}

fn db_schema_diff(left: &Path, right: &Path) -> ExitCode {
    let open = |path: &Path| -> Result<rusqlite::Connection, String> {
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|err| format!("{}: {err}", path.display()))
    };
    let read = |path: &Path| -> Result<std::collections::BTreeMap<String, String>, String> {
        let conn = open(path)?;
        hc_migrate::schema_structure(&conn).map_err(|err| err.to_string())
    };
    let read_text = |path: &Path| -> Result<std::collections::BTreeMap<String, String>, String> {
        let conn = open(path)?;
        hc_migrate::schema_snapshot(&conn).map_err(|err| err.to_string())
    };

    let (left_structure, right_structure) = match (read(left), read(right)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(err), _) | (_, Err(err)) => {
            eprintln!("hc: cannot read {err}");
            return ExitCode::FAILURE;
        }
    };
    let structural = hc_migrate::diff_structure(&left_structure, &right_structure);
    if !structural.is_empty() {
        println!("{} structural difference(s):", structural.len());
        for line in structural {
            println!("- {line}");
        }
        return ExitCode::FAILURE;
    }

    // Same columns/types/indexes. Report declaration-order/formatting drift
    // separately because it does not affect behaviour.
    let textual = match (read_text(left), read_text(right)) {
        (Ok(a), Ok(b)) => hc_migrate::diff_snapshots(&a, &b),
        _ => Vec::new(),
    };
    println!(
        "schemas match structurally ({} objects, {} columns checked)",
        left_structure.len(),
        left_structure
            .iter()
            .filter(|(key, _)| key.starts_with("table "))
            .count()
    );
    if !textual.is_empty() {
        println!(
            "note: {} declaration text difference(s) (column order / comments / whitespace only):",
            textual.len()
        );
        for line in textual {
            println!("  ~ {line}");
        }
    }
    ExitCode::SUCCESS
}

fn doctor() -> ExitCode {
    let layout = PathLayout::from_env();
    println!("happyclaw-rs {} (hc doctor)", hc_core::version());
    println!(
        "home          {}  [{}]",
        layout.root().display(),
        exists_label(layout.root())
    );
    println!(
        "config        {}  [{}]",
        layout.config().display(),
        exists_label(&layout.config())
    );
    println!(
        "database      {}  [{}]",
        layout.db().display(),
        exists_label(&layout.db())
    );
    println!(
        "logs          {}  [{}]",
        layout.logs_dir().display(),
        exists_label(&layout.logs_dir())
    );

    match Config::load() {
        Ok(config) => println!("bind          {}", config.bind_addr()),
        Err(err) => {
            println!("bind          <unresolved: {err}>");
            return ExitCode::FAILURE;
        }
    }

    let sidecar = SidecarProcessor::from_env();
    println!("pipeline      sidecar (Python brain, default); pass `run --pipeline echo` for a model-free smoke test");
    println!("sidecar       {}", sidecar.command_line());
    match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => match runtime.block_on(sidecar.supervisor().probe()) {
            Ok(()) => println!("sidecar probe ok (exit 0 within 5 s)"),
            Err(err) => println!("sidecar probe failed: {err}"),
        },
        Err(err) => println!("sidecar probe skipped: no runtime ({err})"),
    }

    if layout.db().is_file() {
        match Db::open_with_report(layout.db()) {
            Ok(opened) => {
                println!(
                    "schema        version {} (max {})",
                    opened.db.schema_version(),
                    hc_migrate::MAX_SUPPORTED_VERSION
                );
                if !opened.migration.applied.is_empty() {
                    println!("migrations    applied {:?}", opened.migration.applied);
                }
                match (opened.db.count_users(), opened.db.list_agents()) {
                    (Ok(users), Ok(agents)) => {
                        println!("users         {users} row(s)");
                        println!("agents        {} row(s)", agents.len());
                        for agent in agents {
                            println!(
                                "  - {} {} (enabled={})",
                                agent.agent_id, agent.name, agent.enabled
                            );
                        }
                    }
                    (users, agents) => {
                        println!("users         <error: {:?}>", users.err());
                        println!("agents        <error: {:?}>", agents.err());
                    }
                }
            }
            Err(err) => {
                println!("database      <cannot open: {err}>");
                return ExitCode::FAILURE;
            }
        }
    } else {
        println!("agents        <database not created yet>");
    }
    ExitCode::SUCCESS
}

fn exists_label(path: &Path) -> &'static str {
    if path.exists() {
        "exists"
    } else {
        "missing"
    }
}

fn init_tracing(level: &str) {
    let filter = EnvFilter::try_new(level).unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();
}
