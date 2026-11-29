//! `bili` — JSON-only CLI over `bili-core`.
//!
//! Contract: stdout carries exactly one JSON document; diagnostics go to stderr.
//! Exit codes: 0 ok, 2 usage, 3 not logged in, 4 risk/upstream refusal,
//! 5 missing/private, 6 network, 7 missing ffmpeg, 8 upload conflict, 10 internal.

use std::path::PathBuf;

use bili_core::api::Api;
use bili_core::error::{BiliError, BiliResult};
use bili_core::upload::{self, StageArgs};
use bili_core::{frames, report};
use clap::{Parser, Subcommand};

#[derive(Parser, Debug)]
#[command(name = "bili", version, about = "HappyClaw Bilibili CLI (JSON output)")]
struct Cli {
    /// Accepted for compatibility; output is always JSON.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Account: status / qr / poll / logout.
    Auth {
        #[command(subcommand)]
        action: AuthCommand,
    },
    /// Search videos by keyword.
    Search {
        keyword: String,
        #[arg(long, default_value_t = 1)]
        page: u32,
        #[arg(long = "page-size", default_value_t = 20)]
        page_size: u32,
        #[arg(long, default_value = "totalrank")]
        order: String,
    },
    /// Video metadata (accepts BV/av/URL).
    Video { bvid: String },
    /// Subtitle tracks + cues.
    Subtitle {
        bvid: String,
        #[arg(long)]
        cid: Option<i64>,
        #[arg(long, default_value = "zh")]
        lang: String,
    },
    /// DASH play URLs.
    Playurl {
        bvid: String,
        #[arg(long)]
        cid: Option<i64>,
        #[arg(long, default_value_t = 80)]
        qn: u32,
    },
    /// Danmaku (first N entries, ordered by time).
    Danmaku {
        bvid: String,
        #[arg(long)]
        cid: Option<i64>,
        #[arg(long, default_value_t = 200)]
        limit: usize,
    },
    /// Top-level comments.
    Comments {
        bvid: String,
        #[arg(long, default_value_t = 1)]
        page: u32,
        #[arg(long, default_value_t = 20)]
        size: u32,
    },
    /// Write interactions (requires --confirm).
    Interact {
        /// like | coin | fav | follow | comment
        action: String,
        bvid: String,
        /// coin count, comment text, or target uid for follow.
        #[arg(long, default_value = "")]
        value: String,
        /// Target UID for follow.
        #[arg(long)]
        uid: Option<i64>,
        #[arg(long = "folder-id")]
        folder_id: Option<i64>,
        #[arg(long)]
        confirm: bool,
    },
    /// Two-phase publishing.
    Upload {
        #[command(subcommand)]
        action: UploadCommand,
    },
    /// Extract N frames (needs ffmpeg).
    Frames {
        bvid: String,
        #[arg(long)]
        cid: Option<i64>,
        #[arg(long, default_value_t = 6)]
        count: usize,
        #[arg(long = "out-dir")]
        out_dir: Option<String>,
    },
    /// Daily digest reports.
    Report {
        #[command(subcommand)]
        action: ReportCommand,
    },
    /// Environment/cookie diagnosis.
    Doctor,
}

#[derive(Subcommand, Debug)]
enum AuthCommand {
    Status,
    Qr,
    Poll {
        #[arg(long = "qrcode-key")]
        qrcode_key: String,
    },
    Logout,
}

#[derive(Subcommand, Debug)]
enum UploadCommand {
    /// Validate a local file and record a draft (no network writes).
    Stage {
        #[arg(long)]
        file: String,
        #[arg(long)]
        cover: Option<String>,
        #[arg(long)]
        title: String,
        #[arg(long, default_value = "")]
        desc: String,
        #[arg(long, default_value_t = 21)]
        tid: i64,
        #[arg(long, default_value = "")]
        tags: String,
        #[arg(long, default_value_t = 0)]
        dtime: i64,
        #[arg(long, default_value_t = 1)]
        copyright: i64,
    },
    /// Publish a staged draft after explicit confirmation.
    Commit {
        #[arg(long = "stage-id")]
        stage_id: String,
        #[arg(long)]
        confirm: bool,
        #[arg(long = "idempotency-key")]
        idempotency_key: Option<String>,
    },
    /// Resume/retry a commit (same idempotency guarantees).
    Resume {
        #[arg(long = "stage-id")]
        stage_id: String,
        #[arg(long)]
        confirm: bool,
    },
}

#[derive(Subcommand, Debug)]
enum ReportCommand {
    Daily {
        #[arg(long, default_value = "AI Agent")]
        keyword: String,
        #[arg(long, default_value_t = 1)]
        days: i64,
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    List,
}

fn main() {
    let cli = Cli::parse();
    let _ = cli.json;
    match run(cli.command) {
        Ok(value) => {
            println!(
                "{}",
                serde_json::to_string(&value).unwrap_or_else(|_| "{}".into())
            );
        }
        Err(err) => {
            eprintln!("{}: {}", err.code, err.message);
            let payload = serde_json::to_string(&err.to_json())
                .unwrap_or_else(|_| r#"{"error":{"code":"BILI_INTERNAL"}}"#.into());
            println!("{payload}");
            std::process::exit(err.exit_code);
        }
    }
}

fn run(command: Commands) -> BiliResult<serde_json::Value> {
    let api = Api::from_env();
    match command {
        Commands::Auth { action } => match action {
            AuthCommand::Status => api.auth_status(),
            AuthCommand::Qr => api.auth_qr(),
            AuthCommand::Poll { qrcode_key } => api.auth_poll(&qrcode_key),
            AuthCommand::Logout => api.auth_logout(),
        },
        Commands::Search {
            keyword,
            page,
            page_size,
            order,
        } => api.search(&keyword, page, page_size, &order),
        Commands::Video { bvid } => api.video(&bvid),
        Commands::Subtitle { bvid, cid, lang } => api.subtitle(&bvid, cid, &lang),
        Commands::Playurl { bvid, cid, qn } => api.playurl(&bvid, cid, qn),
        Commands::Danmaku { bvid, cid, limit } => api.danmaku(&bvid, cid, limit),
        Commands::Comments { bvid, page, size } => api.comments(&bvid, page, size),
        Commands::Interact {
            action,
            bvid,
            value,
            uid,
            folder_id,
            confirm,
        } => {
            if !confirm {
                return Err(BiliError::usage(
                    "写操作需要 --confirm；请在页面上二次确认后再调用",
                ));
            }
            let payload = uid.map(|id| id.to_string()).unwrap_or(value);
            api.interact(&action, &bvid, &payload, folder_id)
        }
        Commands::Upload { action } => match action {
            UploadCommand::Stage {
                file,
                cover,
                title,
                desc,
                tid,
                tags,
                dtime,
                copyright,
            } => {
                let cover_path = cover.map(PathBuf::from);
                upload::stage(
                    &api,
                    &PathBuf::from(file),
                    cover_path.as_deref(),
                    StageArgs {
                        title,
                        desc,
                        tid,
                        tags,
                        dtime,
                        copyright,
                    },
                )
            }
            UploadCommand::Commit {
                stage_id,
                confirm,
                idempotency_key,
            } => upload::commit(&api, &stage_id, confirm, idempotency_key.as_deref()),
            UploadCommand::Resume { stage_id, confirm } => {
                upload::commit(&api, &stage_id, confirm, None)
            }
        },
        Commands::Frames {
            bvid,
            cid,
            count,
            out_dir,
        } => {
            let dir = out_dir
                .map(PathBuf::from)
                .unwrap_or_else(|| api.paths.root.join("frames"));
            frames::extract(&api, &bvid, cid, count, &dir)
        }
        Commands::Report { action } => match action {
            ReportCommand::Daily {
                keyword,
                days,
                limit,
            } => report::daily(&api, &keyword, days, limit),
            ReportCommand::List => report::list_reports(&api),
        },
        Commands::Doctor => Ok(api.doctor()),
    }
}
