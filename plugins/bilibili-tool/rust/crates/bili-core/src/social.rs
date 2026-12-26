//! Community endpoints: recommendation feed, watch heartbeat, dynamics and DMs.
//!
//! Everything here is used both by explicit CLI commands and by the autonomous
//! loop (`autoloop.rs`), so each function returns a JSON-ready summary and keeps
//! upstream shapes out of callers.

use std::fs;
use std::path::Path;

use serde_json::{json, Value};

use crate::api::Api;
use crate::error::{BiliError, BiliResult};
use crate::util::{
    as_i64, as_str, local_datetime, normalize_url, now_unix, one_line, strip_html,
};

const API_BASE: &str = "https://api.bilibili.com";
const VC_BASE: &str = "https://api.vc.bilibili.com";
const T_REFERER: &str = "https://t.bilibili.com/";
const MESSAGE_REFERER: &str = "https://message.bilibili.com/";

/// Recommendation feed: `rcmd` (home feed) or `popular` (ranking).
pub fn feed(api: &Api, source: &str, limit: usize) -> BiliResult<Value> {
    let limit = limit.clamp(1, 30);
    let source = if source.trim().is_empty() {
        "rcmd"
    } else {
        source.trim()
    };
    let items = match source {
        "rcmd" => {
            let url = api.wbi_url(
                "/x/web-interface/wbi/index/top/feed/rcmd",
                vec![
                    ("fresh_type", "4".to_string()),
                    ("ps", limit.to_string()),
                    ("fresh_idx", "1".to_string()),
                    ("fresh_idx_1h", "1".to_string()),
                    ("fetch_row", limit.to_string()),
                    ("web_location", "1430650".to_string()),
                ],
            )?;
            let data = api.client.get_json(&url, "feed")?;
            let rows = data
                .pointer("/data/item")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            parse_feed_rows(&rows, limit)
        }
        "popular" => {
            let url = format!("{API_BASE}/x/web-interface/popular?pn=1&ps={limit}");
            let data = api.client.get_json(&url, "feed")?;
            let rows = data
                .pointer("/data/list")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            parse_feed_rows(&rows, limit)
        }
        other => {
            return Err(BiliError::usage(format!(
                "未知推荐源: {other}（支持 rcmd / popular）"
            )))
        }
    };
    Ok(json!({
        "source": source,
        "count": items.len(),
        "items": items,
    }))
}

fn parse_feed_rows(rows: &[Value], limit: usize) -> Vec<Value> {
    rows.iter()
        .filter_map(|row| {
            let bvid = as_str(&row["bvid"]);
            if bvid.is_empty() {
                return None;
            }
            let goto = as_str(&row["goto"]);
            if !goto.is_empty() && goto != "av" {
                return None;
            }
            let owner = &row["owner"];
            let stat = &row["stat"];
            let pubdate = as_i64(&row["pubdate"]);
            Some(json!({
                "bvid": bvid,
                "aid": as_i64(&row["id"]).max(as_i64(&row["aid"])),
                "cid": as_i64(&row["cid"]),
                "title": strip_html(&as_str(&row["title"])),
                "author": as_str(&owner["name"]),
                "mid": as_i64(&owner["mid"]),
                "duration": as_i64(&row["duration"]),
                "pubdate": pubdate,
                "pubdate_text": local_datetime(pubdate),
                "pic": normalize_url(&as_str(&row["pic"])),
                "stat": {
                    "view": as_i64(&stat["view"]),
                    "like": as_i64(&stat["like"]),
                    "danmaku": as_i64(&stat["danmaku"]),
                },
                "url": format!("https://www.bilibili.com/video/{bvid}"),
            }))
        })
        .take(limit)
        .collect()
}

/// Report a watch heartbeat so the video lands in the account's history.
pub fn watch(api: &Api, bvid: &str, cid: Option<i64>, seconds: i64) -> BiliResult<Value> {
    api.client.require_csrf("watch")?;
    let info = api.video(bvid)?;
    let resolved_bvid = as_str(&info["bvid"]);
    let aid = as_i64(&info["aid"]);
    let resolved_cid = cid.unwrap_or_else(|| as_i64(&info["cid"]));
    let duration = as_i64(&info["duration"]);
    let played = if duration > 0 {
        seconds.clamp(1, duration)
    } else {
        seconds.max(1)
    };
    let now = now_unix();
    let mid = api.mid().unwrap_or(0);
    let form = vec![
        ("aid", aid.to_string()),
        ("bvid", resolved_bvid.clone()),
        ("cid", resolved_cid.to_string()),
        ("mid", mid.to_string()),
        ("played_time", played.to_string()),
        ("realtime", played.to_string()),
        ("real_played_time", played.to_string()),
        ("video_duration", duration.to_string()),
        ("last_play_progress_time", played.to_string()),
        ("max_play_progress_time", played.to_string()),
        ("start_ts", (now - played).to_string()),
        ("type", "3".to_string()),
        ("dt", "2".to_string()),
        ("play_type", "0".to_string()),
        ("csrf", api.client.csrf.clone()),
    ];
    let data = api.client.post_form(
        &format!("{API_BASE}/x/click-interface/web/heartbeat"),
        &form,
        "watch",
    )?;
    Ok(json!({
        "bvid": resolved_bvid,
        "aid": aid,
        "cid": resolved_cid,
        "played_time": played,
        "duration": duration,
        "recorded": true,
        "upstream": data.get("data").cloned(),
    }))
}

/// Publish a dynamic: plain text when `images` is empty, otherwise image(s).
pub fn dynamic_post(api: &Api, content: &str, images: &[String]) -> BiliResult<Value> {
    api.client.require_csrf("dynamic")?;
    let content = content.trim();
    if content.is_empty() {
        return Err(BiliError::usage("动态内容不能为空"));
    }
    if content.chars().count() > 2000 {
        return Err(BiliError::usage("动态内容超过 2000 字上限"));
    }
    let csrf = api.client.csrf.clone();
    let image_list: Vec<&str> = images
        .iter()
        .map(|item| item.trim())
        .filter(|item| !item.is_empty())
        .collect();
    if image_list.is_empty() {
        let form = vec![
            ("dynamic_id", "0".to_string()),
            ("type", "4".to_string()),
            ("rid", "0".to_string()),
            ("content", content.to_string()),
            ("up_choose_comment", "0".to_string()),
            ("up_close_comment", "0".to_string()),
            (
                "extension",
                r#"{"emoji_type":1,"from":{"emoji_type":1},"flag_cfg":{}}"#.to_string(),
            ),
            ("at_uids", String::new()),
            ("ctrl", "[]".to_string()),
            ("csrf_token", csrf.clone()),
            ("csrf", csrf.clone()),
        ];
        let data = api.client.post_form_with_referer(
            &format!("{VC_BASE}/dynamic_svr/v1/dynamic_svr/create"),
            &form,
            T_REFERER,
            "dynamic",
        )?;
        let mut dynamic_id = as_str(&data["data"]["dynamic_id_str"]);
        if dynamic_id.is_empty() {
            dynamic_id = as_i64(&data["data"]["dynamic_id"]).to_string();
        }
        return Ok(json!({
            "type": "text",
            "dynamic_id": dynamic_id,
            "content": content,
        }));
    }
    if image_list.len() > 9 {
        return Err(BiliError::usage("动态最多附带 9 张图片"));
    }
    let mut pics = Vec::new();
    for image in image_list {
        if image.starts_with("http://") || image.starts_with("https://") {
            pics.push(json!({ "img_src": image }));
        } else {
            pics.push(upload_dynamic_image(api, Path::new(image))?);
        }
    }
    let body = json!({
        "dyn_req": {
            "content": {
                "contents": [{ "raw_text": content, "type": 1, "biz_id": "" }]
            },
            "pics": pics,
            "scene": 2,
            "meta": { "app_meta": { "from": "create.dynamic.web", "mobi_app": "web" } }
        }
    });
    let data = api.client.post_json(
        &format!("{API_BASE}/x/dynamic/feed/create/dyn?csrf={csrf}"),
        &body,
        "dynamic",
    )?;
    Ok(json!({
        "type": "image",
        "dynamic_id": as_str(&data["data"]["dyn_id_str"]),
        "content": content,
        "pics": pics.len(),
    }))
}

fn upload_dynamic_image(api: &Api, path: &Path) -> BiliResult<Value> {
    if !path.is_file() {
        return Err(BiliError::usage(format!(
            "动态图片不存在: {}",
            path.display()
        )));
    }
    let bytes = fs::read(path)?;
    if bytes.len() > 20 * 1024 * 1024 {
        return Err(BiliError::usage("动态图片超过 20MB 上限"));
    }
    let suffix = path
        .extension()
        .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_else(|| "jpg".to_string());
    if !matches!(suffix.as_str(), "jpg" | "jpeg" | "png" | "gif") {
        return Err(BiliError::usage("动态图片仅支持 jpg / png / gif"));
    }
    let mime = match suffix.as_str() {
        "png" => "image/png",
        "gif" => "image/gif",
        _ => "image/jpeg",
    };
    let boundary = format!("----happyclawdyn{}", now_unix());
    let mut body = Vec::new();
    for (name, value) in [
        ("category", "daily"),
        ("biz", "new_dyn"),
        ("csrf", api.client.csrf.as_str()),
    ] {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    }
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file_up\"; filename=\"image.{suffix}\"\r\nContent-Type: {mime}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(&bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let data = api.client.post_bytes(
        &format!("{API_BASE}/x/dynamic/feed/draw/upload_bfs"),
        &body,
        &format!("multipart/form-data; boundary={boundary}"),
        "dynamic",
    )?;
    Ok(json!({
        "img_src": as_str(&data["data"]["image_url"]),
        "img_width": as_i64(&data["data"]["image_width"]),
        "img_height": as_i64(&data["data"]["image_height"]),
        "img_size": data["data"]["img_size"].clone(),
    }))
}

/// Recent dynamics of a user's space (defaults to the logged-in account).
pub fn dynamic_list(api: &Api, uid: Option<i64>, limit: usize) -> BiliResult<Value> {
    api.client.require_login("dynamic")?;
    let host_mid = match uid {
        Some(id) if id > 0 => id,
        _ => api.mid()?,
    };
    let limit = limit.clamp(1, 50);
    let url = api.wbi_url(
        "/x/polymer/web-dynamic/v1/feed/space",
        vec![
            ("host_mid", host_mid.to_string()),
            ("offset", String::new()),
            ("features", "itemOpusStyle".to_string()),
            ("platform", "web".to_string()),
            ("web_location", "333.1387".to_string()),
        ],
    )?;
    let data = api.client.get_json(&url, "dynamic")?;
    let rows = data
        .pointer("/data/items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let items = parse_dynamic_rows(&rows, limit);
    Ok(json!({
        "uid": host_mid,
        "count": items.len(),
        "items": items,
    }))
}

fn parse_dynamic_rows(rows: &[Value], limit: usize) -> Vec<Value> {
    rows.iter()
        .take(limit)
        .map(|row| {
            let modules = &row["modules"];
            let author = &modules["module_author"];
            let dynamic = &modules["module_dynamic"];
            let desc = as_str(&dynamic["desc"]["text"]);
            let text = if desc.is_empty() {
                as_str(&dynamic["major"]["opus"]["summary"]["text"])
            } else {
                desc
            };
            let stat = &modules["module_stat"];
            json!({
                "dynamic_id": as_str(&row["id_str"]),
                "type": as_str(&row["type"]),
                "text": one_line(&text, 500),
                "author": as_str(&author["name"]),
                "mid": as_i64(&author["mid"]),
                "pub_time": as_str(&author["pub_time"]),
                "like": as_i64(&stat["like"]["count"]),
                "comment": as_i64(&stat["comment"]["count"]),
                "forward": as_i64(&stat["forward"]["count"]),
            })
        })
        .collect()
}

/// Recent DM sessions (newest first, as returned by Bilibili).
pub fn dm_sessions(api: &Api) -> BiliResult<Value> {
    api.client.require_login("dm")?;
    let url = format!(
        "{VC_BASE}/session_svr/v1/session_svr/get_sessions?session_type=1&group_id=0&offset=0&size=20&build=0&mobi_app=web"
    );
    let data = api.client.get_json(&url, "dm")?;
    let rows = data
        .pointer("/data/session_list")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let items = parse_sessions(&rows);
    Ok(json!({
        "count": items.len(),
        "items": items,
    }))
}

fn parse_sessions(rows: &[Value]) -> Vec<Value> {
    rows.iter()
        .map(|row| {
            let last = &row["last_msg"];
            let session_ts = as_i64(&row["session_ts"]);
            json!({
                "talker_id": as_i64(&row["talker_id"]),
                "unread_count": as_i64(&row["unread_count"]),
                "ack_seqno": as_i64(&row["ack_seqno"]),
                "max_seqno": as_i64(&row["max_seqno"]),
                "session_ts": session_ts,
                "session_time": local_datetime(if session_ts > 10_000_000_000 { session_ts / 1000 } else { session_ts }),
                "last_msg": {
                    "sender_uid": as_i64(&last["sender_uid"]),
                    "timestamp": as_i64(&last["timestamp"]),
                    "msg_type": as_i64(&last["msg_type"]),
                    "content": decode_msg_content(&as_str(&last["content"])),
                },
            })
        })
        .collect()
}

/// Messages of one DM session, ordered oldest → newest.
pub fn dm_messages(api: &Api, talker_id: i64, size: u32) -> BiliResult<Value> {
    api.client.require_login("dm")?;
    if talker_id <= 0 {
        return Err(BiliError::usage("talker_id 无效"));
    }
    let url = format!(
        "{VC_BASE}/svr_sync/v1/svr_sync/fetch_session_msgs?sender_device_id=1&talker_id={talker_id}&session_type=1&size={}&build=0&mobi_app=web",
        size.clamp(1, 100)
    );
    let data = api.client.get_json(&url, "dm")?;
    let rows = data
        .pointer("/data/messages")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut messages = parse_messages(&rows);
    messages.sort_by_key(|message| {
        (
            as_i64(&message["timestamp"]),
            as_i64(&message["seqno"]),
        )
    });
    Ok(json!({
        "talker_id": talker_id,
        "count": messages.len(),
        "messages": messages,
    }))
}

fn parse_messages(rows: &[Value]) -> Vec<Value> {
    rows.iter()
        .map(|row| {
            let timestamp = as_i64(&row["timestamp"]);
            json!({
                "msg_key": as_i64(&row["msg_key"]),
                "seqno": as_i64(&row["msg_seqno"]),
                "sender_uid": as_i64(&row["sender_uid"]),
                "receiver_id": as_i64(&row["receiver_id"]),
                "msg_type": as_i64(&row["msg_type"]),
                "timestamp": timestamp,
                "time_text": local_datetime(timestamp),
                "content": decode_msg_content(&as_str(&row["content"])),
            })
        })
        .collect()
}

/// Send a plain-text DM to `receiver_id`.
pub fn dm_send(api: &Api, receiver_id: i64, content: &str) -> BiliResult<Value> {
    api.client.require_csrf("dm")?;
    if receiver_id <= 0 {
        return Err(BiliError::usage("私信接收者 UID 无效"));
    }
    let content = content.trim();
    if content.is_empty() {
        return Err(BiliError::usage("私信内容不能为空"));
    }
    if content.chars().count() > 500 {
        return Err(BiliError::usage("私信内容超过 500 字上限"));
    }
    let sender = api.mid()?;
    let csrf = api.client.csrf.clone();
    let timestamp = now_unix();
    let msg_content = json!({ "content": content }).to_string();
    let dev_id = device_id(api);
    let form = vec![
        ("msg[sender_uid]", sender.to_string()),
        ("msg[receiver_id]", receiver_id.to_string()),
        ("msg[receiver_type]", "1".to_string()),
        ("msg[msg_type]", "1".to_string()),
        ("msg[msg_status]", "0".to_string()),
        ("msg[content]", msg_content),
        ("msg[timestamp]", timestamp.to_string()),
        ("msg[new_face_version]", "0".to_string()),
        ("msg[dev_id]", dev_id),
        ("from_firework", "0".to_string()),
        ("build", "0".to_string()),
        ("mobi_app", "web".to_string()),
        ("csrf_token", csrf.clone()),
        ("csrf", csrf.clone()),
    ];
    let data = api.client.post_form_with_referer(
        &format!("{VC_BASE}/web_im/v1/web_im/send_msg"),
        &form,
        MESSAGE_REFERER,
        "dm",
    )?;
    Ok(json!({
        "receiver_id": receiver_id,
        "msg_key": as_i64(&data["data"]["msg_key"]),
        "timestamp": timestamp,
        "content": content,
    }))
}

/// Bilibili wraps message payloads as `{"content":"..."}`; fall back to raw.
fn decode_msg_content(raw: &str) -> String {
    serde_json::from_str::<Value>(raw)
        .ok()
        .and_then(|value| value.get("content").and_then(Value::as_str).map(str::to_string))
        .unwrap_or_else(|| raw.to_string())
}

/// Stable device id (UUID-shaped) derived from the login cookie.
fn device_id(api: &Api) -> String {
    use md5::{Digest, Md5};
    let mut hasher = Md5::new();
    hasher.update(api.client.cookie().as_bytes());
    let hex = hex::encode(hasher.finalize());
    format!(
        "{}-{}-4{}-8{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[13..16],
        &hex[17..20],
        &hex[20..32]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rcmd_rows_and_skips_non_videos() {
        let rows = vec![
            json!({
                "id": 1354614895, "bvid": "BV1Dz42117GZ", "cid": 1548835687, "goto": "av",
                "title": "做<em>数学</em>题", "duration": 882, "pubdate": 1715946937,
                "owner": {"mid": 374484802, "name": "老师"},
                "stat": {"view": 48250, "like": 2959, "danmaku": 433},
                "pic": "//i1.hdslb.com/a.jpg"
            }),
            json!({"id": 99, "bvid": "", "goto": "live", "title": "直播"}),
        ];
        let items = parse_feed_rows(&rows, 10);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["bvid"], "BV1Dz42117GZ");
        assert_eq!(items[0]["aid"], 1354614895);
        assert_eq!(items[0]["title"], "做数学题");
        assert_eq!(items[0]["pic"], "https://i1.hdslb.com/a.jpg");
        assert_eq!(items[0]["stat"]["like"], 2959);
    }

    #[test]
    fn parses_popular_rows_without_goto() {
        let rows = vec![json!({
            "aid": 42, "bvid": "BV1xx411c7mD", "cid": 7, "title": "t",
            "duration": 60, "pubdate": 1, "owner": {"mid": 1, "name": "n"},
            "stat": {"view": 1, "like": 2, "danmaku": 3}, "pic": "http://x/y.jpg"
        })];
        let items = parse_feed_rows(&rows, 10);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["aid"], 42);
    }

    #[test]
    fn parses_dynamic_rows_from_opus_and_desc() {
        let rows = vec![
            json!({
                "id_str": "1", "type": "DYNAMIC_TYPE_WORD",
                "modules": {
                    "module_author": {"name": "me", "mid": 7, "pub_time": "2026-12-24 10:00"},
                    "module_dynamic": {"desc": {"text": "hello"}},
                    "module_stat": {"like": {"count": 3}, "comment": {"count": 1}, "forward": {"count": 0}}
                }
            }),
            json!({
                "id_str": "2", "type": "DYNAMIC_TYPE_DRAW",
                "modules": {
                    "module_author": {"name": "me", "mid": 7, "pub_time": "x"},
                    "module_dynamic": {"desc": null, "major": {"opus": {"summary": {"text": "opus text"}}}},
                    "module_stat": {}
                }
            }),
        ];
        let items = parse_dynamic_rows(&rows, 10);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0]["text"], "hello");
        assert_eq!(items[0]["like"], 3);
        assert_eq!(items[1]["text"], "opus text");
    }

    #[test]
    fn parses_sessions_and_messages() {
        let rows = vec![json!({
            "talker_id": 208259, "unread_count": 2, "ack_seqno": 10, "max_seqno": 12,
            "session_ts": 1_795_478_400_000i64,
            "last_msg": {"sender_uid": 208259, "timestamp": 1_795_478_400i64, "msg_type": 1,
                "content": "{\"content\":\"你好\"}"}
        })];
        let sessions = parse_sessions(&rows);
        assert_eq!(sessions[0]["talker_id"], 208259);
        assert_eq!(sessions[0]["unread_count"], 2);
        assert_eq!(sessions[0]["last_msg"]["content"], "你好");

        let messages = parse_messages(&[json!({
            "msg_key": 55, "msg_seqno": 12, "sender_uid": 208259, "receiver_id": 1,
            "msg_type": 1, "timestamp": 1_795_478_400i64,
            "content": "{\"content\":\"在吗\"}"
        })]);
        assert_eq!(messages[0]["content"], "在吗");
        assert_eq!(messages[0]["seqno"], 12);
    }

    #[test]
    fn decodes_plain_and_json_content() {
        assert_eq!(decode_msg_content("{\"content\":\"hi\"}"), "hi");
        assert_eq!(decode_msg_content("raw"), "raw");
    }
}
