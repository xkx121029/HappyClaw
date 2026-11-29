//! Two-phase upload: `stage` validates and records a draft; `commit` uploads.
//!
//! Nothing is published without `confirm: true`. `BILI_DRY_RUN=1` exercises the
//! whole flow locally and returns a simulated bvid, which is what the plugin's
//! integration tests use.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::api::Api;
use crate::error::{BiliError, BiliResult};
use crate::store::write_atomic;
use crate::util::{as_i64, as_str, local_datetime, now_unix, sha256_file};

const MAX_UPLOAD_BYTES: u64 = 8 * 1024 * 1024 * 1024;
const STAGE_TTL_SECONDS: i64 = 24 * 3600;
const ALLOWED_SUFFIXES: [&str; 8] = ["mp4", "flv", "mkv", "mov", "avi", "wmv", "ts", "webm"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StageArgs {
    pub title: String,
    #[serde(default)]
    pub desc: String,
    #[serde(default = "default_tid")]
    pub tid: i64,
    #[serde(default)]
    pub tags: String,
    #[serde(default)]
    pub dtime: i64,
    #[serde(default = "default_copyright")]
    pub copyright: i64,
}

fn default_tid() -> i64 {
    21
}

fn default_copyright() -> i64 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Stage {
    id: String,
    created_at: i64,
    file: String,
    #[serde(default)]
    name: String,
    size: u64,
    sha256: String,
    #[serde(default)]
    cover: Option<String>,
    args: StageArgs,
    #[serde(default)]
    committed: Option<Value>,
}

fn staging_path(api: &Api, stage_id: &str) -> PathBuf {
    api.paths.staging_dir().join(format!("{stage_id}.json"))
}

/// Copy the source media next to its staging record.
///
/// The Dashboard uploads via multipart, and the host deletes that temp
/// directory as soon as the tool returns; keeping only the original path would
/// make the documented 24h `stage → commit` window unusable.
fn persist_media(
    source: &Path,
    target_dir: &Path,
    stage_id: &str,
    tag: &str,
) -> BiliResult<PathBuf> {
    let suffix = source
        .extension()
        .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let name = if tag.is_empty() {
        format!("{stage_id}.{suffix}")
    } else {
        format!("{stage_id}-{tag}.{suffix}")
    };
    let target = target_dir.join(name);
    fs::copy(source, &target).map_err(|err| {
        BiliError::internal(
            format!("暂存文件复制失败（{}）: {err}", source.display()),
            "upload",
        )
    })?;
    Ok(target)
}

/// Drop staging records (and their media) older than the TTL.
fn purge_expired(api: &Api) {
    let dir = api.paths.staging_dir();
    let Ok(entries) = fs::read_dir(&dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let created = fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<Stage>(&text).ok())
            .map(|stage| stage.created_at)
            .unwrap_or(0);
        if created > 0 && now_unix() - created > STAGE_TTL_SECONDS {
            if let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) {
                remove_staged_files(&dir, stem);
            }
            let _ = fs::remove_file(&path);
        }
    }
}

/// Remove `<stage_id>.<ext>` and `<stage_id>-cover.<ext>`; keep the json record.
fn remove_staged_files(dir: &Path, stage_id: &str) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) == Some("json") {
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("");
        if stem == stage_id || stem == format!("{stage_id}-cover") {
            let _ = fs::remove_file(&path);
        }
    }
}

fn validate_args(args: &StageArgs) -> BiliResult<Vec<String>> {
    let mut warnings = Vec::new();
    let title = args.title.trim();
    let title_len = title.chars().count();
    if title_len == 0 {
        return Err(BiliError::usage("标题不能为空"));
    }
    if title_len > 80 {
        return Err(BiliError::usage("标题不能超过 80 个字符"));
    }
    if title_len > 40 {
        warnings.push("标题超过 40 字，B站列表页会截断显示".to_string());
    }
    if !(1..=9999).contains(&args.tid) {
        return Err(BiliError::usage("tid（分区）必须是 1-9999 的整数"));
    }
    if !matches!(args.copyright, 1 | 2) {
        return Err(BiliError::usage("copyright 只能是 1（自制）或 2（转载）"));
    }
    if args.tags.chars().count() > 200 {
        return Err(BiliError::usage("标签总长度不能超过 200 字符"));
    }
    if args.desc.chars().count() > 2000 {
        return Err(BiliError::usage("简介不能超过 2000 字符"));
    }
    if args.dtime > 0 {
        let now = now_unix();
        if args.dtime < now + 2 * 3600 {
            return Err(BiliError::usage("定时发布时间必须晚于当前时间 2 小时"));
        }
        if args.dtime > now + 15 * 86_400 {
            return Err(BiliError::usage("定时发布会超过 15 天上限"));
        }
    }
    if std::env::var("BILI_DRY_RUN").ok().as_deref() != Some("1") {
        warnings.push("未设置 BILI_DRY_RUN=1：commit 会真实投稿，请确认账号与稿件内容".to_string());
    }
    Ok(warnings)
}

fn validate_file(path: &Path) -> BiliResult<u64> {
    if !path.is_file() {
        return Err(BiliError::usage(format!(
            "视频文件不存在: {}",
            path.display()
        )));
    }
    let suffix = path
        .extension()
        .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if !ALLOWED_SUFFIXES.contains(&suffix.as_str()) {
        return Err(BiliError::usage(format!(
            "不支持的文件类型 .{suffix}（支持 mp4/flv/mkv/mov/avi/wmv/ts/webm）"
        )));
    }
    let size = fs::metadata(path)?.len();
    if size == 0 {
        return Err(BiliError::usage("视频文件为空"));
    }
    if size > MAX_UPLOAD_BYTES {
        return Err(BiliError::usage("视频文件超过 8GB 上限"));
    }
    Ok(size)
}

pub fn stage(api: &Api, file: &Path, cover: Option<&Path>, args: StageArgs) -> BiliResult<Value> {
    let size = validate_file(file)?;
    let warnings = validate_args(&args)?;
    if let Some(cover_path) = cover {
        if !cover_path.is_file() {
            return Err(BiliError::usage(format!(
                "封面不存在: {}",
                cover_path.display()
            )));
        }
    }
    api.paths.ensure()?;
    fs::create_dir_all(api.paths.staging_dir())?;
    purge_expired(api);

    let sha256 = sha256_file(file)?;
    let stage_id = format!("{}-{}", now_unix(), &sha256[..12.min(sha256.len())]);
    let staging_dir = api.paths.staging_dir();
    let stored_file = persist_media(file, &staging_dir, &stage_id, "")?;
    let stored_cover = match cover {
        Some(path) => Some(persist_media(path, &staging_dir, &stage_id, "cover")?),
        None => None,
    };
    let stage = Stage {
        id: stage_id.clone(),
        created_at: now_unix(),
        file: stored_file.to_string_lossy().to_string(),
        name: file
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default(),
        size,
        sha256: sha256.clone(),
        cover: stored_cover.map(|path| path.to_string_lossy().to_string()),
        args: args.clone(),
        committed: None,
    };
    let payload = serde_json::to_vec_pretty(&stage)?;
    write_atomic(&staging_path(api, &stage_id), &payload)?;

    Ok(json!({
        "stage_id": stage_id,
        "expires_at": stage.created_at + STAGE_TTL_SECONDS,
        "expires_text": local_datetime(stage.created_at + STAGE_TTL_SECONDS),
        "warnings": warnings,
        "preview": {
            "title": args.title,
            "desc": args.desc,
            "tid": args.tid,
            "tags": args.tags.split(',').map(str::trim).filter(|t| !t.is_empty()).collect::<Vec<_>>(),
            "copyright": args.copyright,
            "dtime": args.dtime,
            "dtime_text": if args.dtime > 0 { local_datetime(args.dtime) } else { "立即投稿".to_string() },
            "file": {
                "name": stage.name,
                "size": size,
                "sha256": sha256,
            },
            "cover": stage.cover,
        },
    }))
}

pub fn commit(
    api: &Api,
    stage_id: &str,
    confirm: bool,
    _idempotency_key: Option<&str>,
) -> BiliResult<Value> {
    let path = staging_path(api, stage_id);
    let text = fs::read_to_string(&path)
        .map_err(|_| BiliError::upload_conflict("staging 记录不存在或已过期，请重新选择文件"))?;
    let mut stage: Stage = serde_json::from_str(&text)?;

    if let Some(done) = stage.committed.clone() {
        return Ok(json!({
            "stage_id": stage.id,
            "bvid": done["bvid"].clone(),
            "aid": done["aid"].clone(),
            "idempotent": true,
            "mindful": "该 staging 已提交过，未重复投稿",
        }));
    }
    if now_unix() - stage.created_at > STAGE_TTL_SECONDS {
        remove_staged_files(&api.paths.staging_dir(), &stage.id);
        let _ = fs::remove_file(&path);
        return Err(BiliError::upload_conflict(
            "staging 已超过 24 小时，请重新 stage",
        ));
    }
    let file_path = PathBuf::from(&stage.file);
    let current_hash = sha256_file(&file_path)
        .map_err(|_| BiliError::upload_conflict("源视频已被移动或删除，请重新 stage"))?;
    if current_hash != stage.sha256 {
        return Err(BiliError::upload_conflict(
            "源视频内容已变化（sha256 不一致），请重新 stage",
        ));
    }

    let dry_run = std::env::var("BILI_DRY_RUN").ok().as_deref() == Some("1");
    if !dry_run && !confirm {
        return Err(BiliError::usage(
            "真实投稿需要 confirm=true（请让用户在页面上二次确认）",
        ));
    }

    if dry_run {
        return Ok(json!({
            "stage_id": stage.id,
            "dry_run": true,
            "phase": "dry-run",
            "bvid": "BVdryrun000000",
            "aid": 0,
            "uploaded_bytes": stage.size,
            "note": "BILI_DRY_RUN=1：已校验文件与元数据，未向 B站发起写请求",
        }));
    }

    api.client.require_csrf("upload")?;
    let result = upload_and_publish(api, &stage)?;
    stage.committed = Some(result.clone());
    write_atomic(&path, &serde_json::to_vec_pretty(&stage)?)?;
    // Keep only the idempotency record; media can be gigabytes.
    remove_staged_files(&api.paths.staging_dir(), &stage.id);
    Ok(json!({
        "stage_id": stage.id,
        "dry_run": false,
        "bvid": result["bvid"].clone(),
        "aid": result["aid"].clone(),
        "phase": "published",
    }))
}

struct Preupload {
    endpoint: String,
    upos_uri: String,
    biz_id: i64,
    chunk_size: usize,
}

fn upload_and_publish(api: &Api, stage: &Stage) -> BiliResult<Value> {
    let file_path = PathBuf::from(&stage.file);
    let name = if stage.name.is_empty() {
        file_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "video.mp4".to_string())
    } else {
        stage.name.clone()
    };

    let cover_url = match stage.cover.as_deref() {
        Some(path) => upload_cover(api, Path::new(path))?,
        None => String::new(),
    };

    let pre = preupload(api, &name, stage.size)?;
    let upload_id = init_upload(api, &pre, stage.size)?;
    let parts = put_chunks(api, &pre, &upload_id, &file_path, stage.size)?;
    finish_upload(api, &pre, &upload_id, stage.size, parts)?;

    let csrf = api.client.csrf.clone();
    let body = build_add_body(stage, &pre, &cover_url);
    let data = api.client.post_json(
        &format!(
            "https://member.bilibili.com/x/vu/web/add/v3?ts={}&csrf={}",
            now_unix(),
            csrf
        ),
        &body,
        "upload",
    )?;
    Ok(json!({
        "bvid": as_str(&data["data"]["bvid"]),
        "aid": as_i64(&data["data"]["aid"]),
    }))
}

fn preupload(api: &Api, name: &str, size: u64) -> BiliResult<Preupload> {
    let url = format!(
        "https://member.bilibili.com/preupload?name={}&size={size}&r=upos&profile=ugcfx/bup&ssl=0&version=2.14.0&build=2140000",
        crate::util::url_encode(name)
    );
    let data = api.client.get_json(&url, "upload")?;
    if as_i64(&data["OK"]) != 1 {
        return Err(BiliError::risk(
            "preupload 被拒绝（账号可能无投稿权限）",
            "upload",
        ));
    }
    let endpoint = as_str(&data["endpoint"]);
    let upos_uri = as_str(&data["upos_uri"]);
    if endpoint.is_empty() || upos_uri.is_empty() {
        return Err(BiliError::risk(
            "preupload 返回缺少 endpoint/upos_uri",
            "upload",
        ));
    }
    let chunk_size = as_i64(&data["chunk_size"]);
    Ok(Preupload {
        endpoint,
        upos_uri,
        biz_id: as_i64(&data["biz_id"]),
        chunk_size: if chunk_size > 0 {
            (chunk_size as usize).clamp(1 << 20, 8 << 20)
        } else {
            4 << 20
        },
    })
}

fn upos_base(pre: &Preupload) -> String {
    let endpoint = if pre.endpoint.starts_with("//") {
        format!("https:{}", pre.endpoint)
    } else if pre.endpoint.starts_with("http") {
        pre.endpoint.clone()
    } else {
        format!("https://{}", pre.endpoint)
    };
    let path = pre.upos_uri.trim_start_matches("upos://");
    format!("{}/{}", endpoint.trim_end_matches('/'), path)
}

fn join_query(base: &str, extra: &str) -> String {
    let sep = if base.contains('?') { '&' } else { '?' };
    format!("{base}{sep}{extra}")
}

fn init_upload(api: &Api, pre: &Preupload, size: u64) -> BiliResult<String> {
    let url = join_query(
        &upos_base(pre),
        &format!("uploads=&output=json&profile=ugcfx/bup&filesize={size}"),
    );
    let data = api.client.post_empty(&url, "upload")?;
    let upload_id = data
        .get("upload_id")
        .or_else(|| data.get("uploadId"))
        .map(as_str)
        .unwrap_or_default();
    if upload_id.is_empty() {
        return Err(BiliError::risk(
            "UPOS 初始化失败：未返回 upload_id",
            "upload",
        ));
    }
    Ok(upload_id)
}

fn put_chunks(
    api: &Api,
    pre: &Preupload,
    upload_id: &str,
    file: &Path,
    size: u64,
) -> BiliResult<u32> {
    let mut handle = File::open(file)?;
    let mut buffer = vec![0u8; pre.chunk_size];
    let mut part = 1u32;
    let mut offset = 0u64;
    loop {
        let read = handle.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        let start = offset;
        let end = offset + read as u64 - 1;
        let url = join_query(
            &upos_base(pre),
            &format!("partNumber={part}&uploadId={upload_id}&output=json&profile=ugcfx/bup"),
        );
        let range = format!("bytes {start}-{end}/{size}");
        api.client.put_bytes(
            &url,
            &buffer[..read],
            &[("Content-Range", &range)],
            "upload",
        )?;
        offset += read as u64;
        part += 1;
    }
    if part == 1 {
        return Err(BiliError::usage("视频文件为空，无法分片上传"));
    }
    Ok(part - 1)
}

fn finish_upload(
    api: &Api,
    pre: &Preupload,
    upload_id: &str,
    size: u64,
    parts: u32,
) -> BiliResult<()> {
    let url = join_query(
        &upos_base(pre),
        &format!(
            "output=json&profile=ugcfx/bup&uploadId={upload_id}&biz_id={}&filesize={size}&partNumber={parts}",
            pre.biz_id
        ),
    );
    let data = api.client.post_empty(&url, "upload")?;
    if let Some(ok) = data.get("OK").and_then(Value::as_i64) {
        if ok != 1 {
            return Err(BiliError::risk(format!("UPOS 合并失败: {data}"), "upload"));
        }
    }
    Ok(())
}

fn build_add_body(stage: &Stage, pre: &Preupload, cover_url: &str) -> Value {
    let filename = pre
        .upos_uri
        .trim_start_matches("upos://")
        .rsplit('/')
        .next()
        .unwrap_or("video.mp4")
        .split('?')
        .next()
        .unwrap_or("video.mp4")
        .to_string();
    let mut body = json!({
        "copyright": stage.args.copyright,
        "source": if stage.args.copyright == 2 { "转载自网络" } else { "" },
        "title": stage.args.title,
        "tid": stage.args.tid,
        "tag": stage.args.tags.split(',').map(str::trim).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(","),
        "desc": stage.args.desc,
        "cover": cover_url,
        "videos": [{
            "title": stage.args.title,
            "filename": filename,
            "desc": stage.args.desc,
            "cid": 0,
        }],
    });
    if stage.args.dtime > 0 {
        body["dtime"] = json!(stage.args.dtime);
    }
    body
}

fn upload_cover(api: &Api, path: &Path) -> BiliResult<String> {
    let bytes = fs::read(path)?;
    if bytes.len() > 5 * 1024 * 1024 {
        return Err(BiliError::usage("封面不能超过 5MB"));
    }
    let boundary = format!("----happyclawbili{}", now_unix());
    let suffix = path
        .extension()
        .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_else(|| "jpg".to_string());
    let mime = match suffix.as_str() {
        "png" => "image/png",
        "webp" => "image/webp",
        _ => "image/jpeg",
    };
    let mut body = Vec::new();
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"cover\"; filename=\"cover.{suffix}\"\r\nContent-Type: {mime}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(&bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let url = format!(
        "https://member.bilibili.com/x/vu/web/cover/up?ts={}&csrf={}",
        now_unix(),
        api.client.csrf
    );
    let data = api.client.post_bytes(
        &url,
        &body,
        &format!("multipart/form-data; boundary={boundary}"),
        "upload",
    )?;
    Ok(as_str(&data["data"]["url"]))
}
