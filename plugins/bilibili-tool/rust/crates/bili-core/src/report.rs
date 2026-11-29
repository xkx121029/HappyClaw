//! Daily digest: search → filter last 24h → Markdown + index entry.
//!
//! Writes `<data>/reports/<YYYY-MM-DD>.md` and `<data>/reports/index.json`.
//! Same-day runs overwrite, which keeps cron retries idempotent.

use std::fs;

use serde_json::{json, Value};

use crate::api::Api;
use crate::error::BiliResult;
use crate::store::write_atomic;
use crate::util::{as_i64, as_str, local_date, local_datetime, now_unix};

pub fn daily(api: &Api, keyword: &str, days: i64, limit: usize) -> BiliResult<Value> {
    let days = days.clamp(1, 7);
    let now = now_unix();
    let cutoff = now - days * 86_400;
    let today = local_date(now);
    let search = api.search(keyword, 1, 50, "pubdate")?;
    let mut items = Vec::new();
    for item in search["items"].as_array().cloned().unwrap_or_default() {
        if as_i64(&item["pubdate"]) < cutoff {
            continue;
        }
        if items.len() >= limit {
            break;
        }
        items.push(item);
    }

    let reports = api.paths.reports_dir();
    fs::create_dir_all(&reports)?;

    let mut markdown = String::new();
    markdown.push_str(&format!("# B站每日简报 · {today}\n\n"));
    markdown.push_str(&format!(
        "- 关键词：`{keyword}`\n- 时间范围：最近 {days} 天\n- 生成时间：{}\n- 条目数：{}\n\n",
        local_datetime(now),
        items.len()
    ));
    if items.is_empty() {
        markdown.push_str("_今天没有命中新的视频。_\n");
    } else {
        markdown.push_str("| # | 标题 | UP主 | 播放 | 发布 |\n|---|---|---|---|---|\n");
        for (index, item) in items.iter().enumerate() {
            markdown.push_str(&format!(
                "| {} | [{}]({}) | {} | {} | {} |\n",
                index + 1,
                as_str(&item["title"]).replace('|', "\\|"),
                as_str(&item["url"]),
                as_str(&item["author"]),
                as_i64(&item["play"]),
                as_str(&item["pubdate_text"]),
            ));
        }
        markdown.push_str("\n---\n\n");
        for (index, item) in items.iter().enumerate() {
            markdown.push_str(&format!(
                "## {}. {}\n\n- UP主：{}\n- 播放：{} · 弹幕：{}\n- 发布：{}\n- 链接：{}\n\n{}\n\n",
                index + 1,
                as_str(&item["title"]),
                as_str(&item["author"]),
                as_i64(&item["play"]),
                as_i64(&item["danmaku"]),
                as_str(&item["pubdate_text"]),
                as_str(&item["url"]),
                as_str(&item["description"]),
            ));
        }
    }

    let file_name = format!("{today}.md");
    let path = reports.join(&file_name);
    write_atomic(&path, markdown.as_bytes())?;

    let index_path = reports.join("index.json");
    let mut rows: Vec<Value> = fs::read_to_string(&index_path)
        .ok()
        .and_then(|text| serde_json::from_str::<Vec<Value>>(&text).ok())
        .unwrap_or_default();
    rows.retain(|row| as_str(&row["date"]) != today || as_str(&row["keyword"]) != keyword);
    rows.insert(
        0,
        json!({
            "date": today,
            "keyword": keyword,
            "count": items.len(),
            "generated_at": now,
            "path": file_name,
            "preview": items.iter().take(3).map(|item| as_str(&item["title"])).collect::<Vec<_>>(),
        }),
    );
    rows.truncate(90);
    write_atomic(&index_path, &serde_json::to_vec_pretty(&rows)?)?;

    Ok(json!({
        "date": today,
        "keyword": keyword,
        "days": days,
        "count": items.len(),
        "path": file_name,
        "absolute_path": path.to_string_lossy(),
        "items": items,
    }))
}

pub fn list_reports(api: &Api) -> BiliResult<Value> {
    let index_path = api.paths.reports_dir().join("index.json");
    let rows: Vec<Value> = fs::read_to_string(&index_path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    Ok(json!({ "reports": rows }))
}
