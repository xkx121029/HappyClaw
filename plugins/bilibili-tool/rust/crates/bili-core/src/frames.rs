//! Frame extraction: Bilibili streams have no public storyboard API for every
//! video, so we delegate to a local `ffmpeg` and report its absence explicitly.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};

use crate::api::Api;
use crate::error::{BiliError, BiliResult};
use crate::util::as_i64;

pub fn ffmpeg_available() -> bool {
    which("ffmpeg").is_some()
}

fn which(binary: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(if cfg!(windows) {
            format!("{binary}.exe")
        } else {
            binary.to_string()
        });
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub fn extract(
    api: &Api,
    bvid: &str,
    cid: Option<i64>,
    count: usize,
    out_dir: &Path,
) -> BiliResult<Value> {
    let ffmpeg = which("ffmpeg").ok_or_else(BiliError::ffmpeg_missing)?;
    let (bvid, cid) = api.resolve_cid(bvid, cid)?;
    let count = count.clamp(1, 20);
    let play = api.playurl(&bvid, Some(cid), 80)?;
    let stream = play["video"]
        .as_array()
        .and_then(|rows| rows.first())
        .and_then(|row| row["base_url"].as_str())
        .ok_or_else(|| BiliError::not_found("没有可用的视频流（可能需要登录或大会员）", "frames"))?
        .to_string();
    let duration = as_i64(&api.video(&bvid)?["duration"]).max(1);

    std::fs::create_dir_all(out_dir)?;
    let mut frames = Vec::new();
    for index in 0..count {
        let seconds = (duration as f64) * (index as f64 + 0.5) / (count as f64);
        let target = out_dir.join(format!("{bvid}-{cid}-{index:02}.jpg"));
        let mut command = Command::new(&ffmpeg);
        command
            .arg("-hide_banner")
            .arg("-loglevel")
            .arg("error")
            .arg("-y")
            .arg("-ss")
            .arg(format!("{seconds:.2}"))
            .arg("-i")
            .arg(&stream)
            .arg("-frames:v")
            .arg("1")
            .arg("-vf")
            .arg("scale=640:-2")
            .arg("-q:v")
            .arg("3")
            .arg(&target);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let output = command
            .output()
            .map_err(|err| BiliError::internal(format!("执行 ffmpeg 失败: {err}"), "frames"))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(BiliError::internal(
                format!(
                    "ffmpeg 抽帧失败: {}",
                    stderr.chars().take(300).collect::<String>()
                ),
                "frames",
            ));
        }
        frames.push(json!({
            "time": (seconds * 100.0).round() / 100.0,
            "path": target.to_string_lossy(),
        }));
    }
    Ok(json!({
        "bvid": bvid,
        "cid": cid,
        "count": frames.len(),
        "frames": frames,
    }))
}
