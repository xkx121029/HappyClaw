//! Bilibili read/write endpoints, shaped for the plugin UI.

use std::cell::RefCell;
use std::io::Read;

use serde_json::{json, Value};

use crate::error::{BiliError, BiliResult};
use crate::http::{check_api_code, Client};
use crate::store::{load_credentials, qr_svg, Credentials, Paths};
use crate::util::{
    as_i64, as_str, local_datetime, normalize_url, now_unix, one_line, parse_bvid, strip_html,
};
use crate::wbi::{self, WbiKeys};

const API_BASE: &str = "https://api.bilibili.com";
const PASSPORT_BASE: &str = "https://passport.bilibili.com";

pub struct Api {
    pub client: Client,
    pub paths: Paths,
    wbi: RefCell<Option<WbiKeys>>,
}

impl Api {
    pub fn new(paths: Paths, creds: &Credentials) -> Self {
        Self {
            client: Client::new(creds),
            paths,
            wbi: RefCell::new(None),
        }
    }

    pub fn from_env() -> Self {
        let paths = Paths::resolve();
        let creds = load_credentials(&paths);
        Self::new(paths, &creds)
    }

    fn keys(&self) -> BiliResult<WbiKeys> {
        if let Some(keys) = self.wbi.borrow().as_ref() {
            if keys.is_fresh() {
                return Ok(keys.clone());
            }
        }
        if let Some(keys) = wbi::load_cache(&self.paths.wbi_cache()) {
            *self.wbi.borrow_mut() = Some(keys.clone());
            return Ok(keys);
        }
        let nav = self.raw_nav()?;
        let keys = WbiKeys::from_nav(&nav);
        if keys.img_key.is_empty() || keys.sub_key.is_empty() {
            return Err(BiliError::risk("获取 WBI 签名密钥失败", "wbi"));
        }
        wbi::save_cache(&self.paths.wbi_cache(), &keys);
        *self.wbi.borrow_mut() = Some(keys.clone());
        Ok(keys)
    }

    pub(crate) fn wbi_url(
        &self,
        endpoint: &str,
        mut pairs: Vec<(&str, String)>,
    ) -> BiliResult<String> {
        let keys = self.keys()?;
        pairs.retain(|(_, value)| !value.is_empty());
        let query = keys.sign(&pairs);
        Ok(format!("{API_BASE}{endpoint}?{query}"))
    }

    fn raw_nav(&self) -> BiliResult<Value> {
        let text = self
            .client
            .get_text(&format!("{API_BASE}/x/web-interface/nav"), "auth")?;
        Ok(serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    pub fn auth_status(&self) -> BiliResult<Value> {
        let nav = self.raw_nav()?;
        let code = as_i64(&nav["code"]);
        let logged_in =
            code == 0 && nav.pointer("/data/isLogin").and_then(Value::as_bool) == Some(true);
        Ok(json!({
            "logged_in": logged_in,
            "mid": if logged_in { as_i64(&nav["data"]["mid"]) } else { 0 },
            "uname": if logged_in { as_str(&nav["data"]["uname"]) } else { String::new() },
            "level": if logged_in { as_i64(&nav["data"]["level_info"]["current_level"]) } else { 0 },
            "vip": if logged_in { nav.pointer("/data/vipStatus").and_then(Value::as_i64).unwrap_or(0) } else { 0 },
            "cookie_present": !self.client.cookie().is_empty(),
            "upstream_code": code,
        }))
    }

    pub fn auth_qr(&self) -> BiliResult<Value> {
        let data = self.client.get_json(
            &format!("{PASSPORT_BASE}/x/passport-login/web/qrcode/generate"),
            "auth",
        )?;
        let url = as_str(&data["data"]["url"]);
        let key = as_str(&data["data"]["qrcode_key"]);
        if url.is_empty() || key.is_empty() {
            return Err(BiliError::risk("登录二维码生成失败", "auth"));
        }
        Ok(json!({
            "url": url,
            "qrcode_key": key,
            "qr_svg": qr_svg(&url)?,
            "expires_in": 180,
        }))
    }

    /// Poll a login QR. On success the cookie is persisted and returned.
    pub fn auth_poll(&self, qrcode_key: &str) -> BiliResult<Value> {
        if qrcode_key.trim().is_empty() {
            return Err(BiliError::usage("缺少 qrcode_key"));
        }
        let url = format!(
            "{PASSPORT_BASE}/x/passport-login/web/qrcode/poll?qrcode_key={}",
            crate::util::url_encode(qrcode_key)
        );
        let text = self.client.get_text(&url, "auth")?;
        let value: Value = serde_json::from_str(&text)
            .map_err(|err| BiliError::risk(format!("扫码轮询返回非 JSON（{err}）"), "auth"))?;
        check_api_code(&value, "auth")?;
        let upstream = as_i64(&value["data"]["code"]);
        let (status, logged_in) = match upstream {
            0 => ("confirmed", true),
            86_101 => ("waiting", false),
            86_090 => ("scanned", false),
            86_038 => ("expired", false),
            _ => ("unknown", false),
        };
        if !logged_in {
            return Ok(json!({
                "status": status,
                "logged_in": false,
                "upstream_code": upstream,
                "message": as_str(&value["data"]["message"]),
            }));
        }
        let login_url = as_str(&value["data"]["url"]);
        let creds = Credentials::from_login_url(&login_url);
        if !creds.is_logged_in() {
            return Err(BiliError::risk("登录成功但未能解析出 Cookie", "auth"));
        }
        crate::store::save_credentials(&self.paths, &creds)?;
        let status = self.auth_status()?;
        Ok(json!({
            "status": status,
            "logged_in": true,
            "mid": status["mid"].clone(),
            "uname": status["uname"].clone(),
        }))
    }

    pub fn auth_logout(&self) -> BiliResult<Value> {
        let removed = crate::store::clear_credentials(&self.paths)?;
        Ok(json!({ "logged_out": true, "removed": removed }))
    }

    pub fn search(
        &self,
        keyword: &str,
        page: u32,
        page_size: u32,
        order: &str,
    ) -> BiliResult<Value> {
        if keyword.trim().is_empty() {
            return Err(BiliError::usage("搜索关键词不能为空"));
        }
        let url = self.wbi_url(
            "/x/web-interface/wbi/search/type",
            vec![
                ("search_type", "video".into()),
                ("keyword", keyword.trim().into()),
                ("page", page.max(1).to_string()),
                ("page_size", page_size.clamp(1, 50).to_string()),
                ("order", order.to_string()),
            ],
        )?;
        let data = self.client.get_json(&url, "search")?;
        let items = data
            .pointer("/data/result")
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter(|row| {
                        as_str(&row["type"]).is_empty() || as_str(&row["type"]) == "video"
                    })
                    .map(|row| {
                        let bvid = as_str(&row["bvid"]);
                        json!({
                            "bvid": bvid,
                            "aid": as_i64(&row["aid"]),
                            "title": strip_html(&as_str(&row["title"])),
                            "author": strip_html(&as_str(&row["author"])),
                            "mid": as_i64(&row["mid"]),
                            "play": as_i64(&row["play"]),
                            "danmaku": as_i64(&row["video_review"]),
                            "duration": as_str(&row["duration"]),
                            "pubdate": as_i64(&row["pubdate"]),
                            "pubdate_text": local_datetime(as_i64(&row["pubdate"])),
                            "pic": normalize_url(&as_str(&row["pic"])),
                            "description": one_line(&strip_html(&as_str(&row["description"])), 160),
                            "url": format!("https://www.bilibili.com/video/{bvid}"),
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        Ok(json!({
            "keyword": keyword,
            "page": page,
            "page_size": page_size,
            "total": as_i64(&data["data"]["numResults"]),
            "items": items,
        }))
    }

    pub fn video(&self, bvid: &str) -> BiliResult<Value> {
        let bvid = parse_bvid(bvid)?;
        let id_param = if let Some(aid) = bvid.strip_prefix("av") {
            format!("aid={aid}")
        } else {
            format!("bvid={bvid}")
        };
        let data = self.client.get_json(
            &format!("{API_BASE}/x/web-interface/view?{id_param}"),
            "video",
        )?;
        let body = &data["data"];
        let pages = body["pages"]
            .as_array()
            .map(|rows| {
                rows.iter()
                    .map(|row| {
                        json!({
                            "cid": as_i64(&row["cid"]),
                            "page": as_i64(&row["page"]),
                            "part": as_str(&row["part"]),
                            "duration": as_i64(&row["duration"]),
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let cid = pages
            .first()
            .map(|row| as_i64(&row["cid"]))
            .unwrap_or_else(|| as_i64(&body["cid"]));
        Ok(json!({
            "bvid": as_str(&body["bvid"]),
            "aid": as_i64(&body["aid"]),
            "cid": cid,
            "title": as_str(&body["title"]),
            "desc": as_str(&body["desc"]),
            "pic": normalize_url(&as_str(&body["pic"])),
            "duration": as_i64(&body["duration"]),
            "pubdate": as_i64(&body["pubdate"]),
            "pubdate_text": local_datetime(as_i64(&body["pubdate"])),
            "owner": {
                "mid": as_i64(&body["owner"]["mid"]),
                "name": as_str(&body["owner"]["name"]),
            },
            "stat": {
                "view": as_i64(&body["stat"]["view"]),
                "danmaku": as_i64(&body["stat"]["danmaku"]),
                "reply": as_i64(&body["stat"]["reply"]),
                "favorite": as_i64(&body["stat"]["favorite"]),
                "coin": as_i64(&body["stat"]["coin"]),
                "like": as_i64(&body["stat"]["like"]),
                "share": as_i64(&body["stat"]["share"]),
            },
            "pages": pages,
            "url": format!("https://www.bilibili.com/video/{}", as_str(&body["bvid"])),
        }))
    }

    pub fn subtitle(&self, bvid: &str, cid: Option<i64>, lang: &str) -> BiliResult<Value> {
        let (bvid, cid) = self.resolve_cid(bvid, cid)?;
        let url = self.wbi_url(
            "/x/player/wbi/v2",
            vec![("bvid", bvid.clone()), ("cid", cid.to_string())],
        )?;
        let data = self.client.get_json(&url, "subtitle")?;
        let tracks = data
            .pointer("/data/subtitle/subtitles")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let available = tracks
            .iter()
            .map(|track| {
                json!({
                    "lan": as_str(&track["lan"]),
                    "lan_doc": as_str(&track["lan_doc"]),
                    "ai_status": as_i64(&track["ai_status"]),
                })
            })
            .collect::<Vec<_>>();
        let chosen = tracks
            .iter()
            .find(|track| lang.is_empty() || as_str(&track["lan"]).starts_with(lang))
            .or_else(|| tracks.first());
        let Some(track) = chosen else {
            return Ok(json!({
                "bvid": bvid,
                "cid": cid,
                "lang": lang,
                "count": 0,
                "available": available,
                "items": [],
                "note": "该视频没有可用字幕",
            }));
        };
        let raw_url = as_str(&track["subtitle_url"]);
        let track_url = if raw_url.starts_with("//") {
            normalize_url(&raw_url)
        } else if raw_url.starts_with("http") {
            raw_url.clone()
        } else {
            format!("https:{raw_url}")
        };
        let body = if track_url.is_empty() {
            Value::Null
        } else {
            self.client.get_json(&track_url, "subtitle")?
        };
        let items = body["body"]
            .as_array()
            .map(|rows| {
                rows.iter()
                    .map(|row| {
                        json!({
                            "from": row["from"].as_f64().unwrap_or(0.0),
                            "to": row["to"].as_f64().unwrap_or(0.0),
                            "content": as_str(&row["content"]),
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        Ok(json!({
            "bvid": bvid,
            "cid": cid,
            "lang": as_str(&track["lan"]),
            "label": as_str(&track["lan_doc"]),
            "count": items.len(),
            "available": available,
            "items": items,
        }))
    }

    pub fn playurl(&self, bvid: &str, cid: Option<i64>, qn: u32) -> BiliResult<Value> {
        let (bvid, cid) = self.resolve_cid(bvid, cid)?;
        let url = self.wbi_url(
            "/x/player/wbi/playurl",
            vec![
                ("bvid", bvid.clone()),
                ("cid", cid.to_string()),
                ("qn", qn.to_string()),
                ("fnval", "16".to_string()),
                ("fourk", "1".to_string()),
            ],
        )?;
        let data = self.client.get_json(&url, "playurl")?;
        let body = &data["data"];
        let collect = |key: &str| {
            body["dash"][key]
                .as_array()
                .map(|rows| {
                    rows.iter()
                        .map(|row| {
                            json!({
                                "id": as_i64(&row["id"]),
                                "base_url": as_str(&row["baseUrl"]),
                                "backup_url": row["backupUrl"].as_array().map(|urls| urls.iter().map(as_str).collect::<Vec<_>>()).unwrap_or_default(),
                                "codecs": as_str(&row["codecs"]),
                                "width": as_i64(&row["width"]),
                                "height": as_i64(&row["height"]),
                                "bandwidth": as_i64(&row["bandwidth"]),
                                "mime": as_str(&row["mimeType"]),
                            })
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        };
        Ok(json!({
            "bvid": bvid,
            "cid": cid,
            "quality": as_i64(&body["quality"]),
            "accept_quality": body["accept_quality"].clone(),
            "video": collect("video"),
            "audio": collect("audio"),
            "durl": body["durl"].clone(),
        }))
    }

    pub fn danmaku(&self, bvid: &str, cid: Option<i64>, limit: usize) -> BiliResult<Value> {
        let (bvid, cid) = self.resolve_cid(bvid, cid)?;
        let url = format!("{API_BASE}/x/v1/dm/list.so?oid={cid}");
        let bytes = self.client.get_bytes(&url, "danmaku")?;
        let xml = decode_danmaku(&bytes)?;
        let mut items = Vec::new();
        for (params, text) in parse_danmaku_xml(&xml) {
            let bits: Vec<&str> = params.split(',').collect();
            let time: f64 = bits.first().and_then(|v| v.parse().ok()).unwrap_or(0.0);
            let mode = bits.get(1).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
            let color = bits
                .get(3)
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(16_777_215);
            items.push(json!({
                "time": time,
                "mode": mode,
                "color": format!("#{color:06x}"),
                "text": text,
            }));
            if items.len() >= limit {
                break;
            }
        }
        Ok(json!({
            "bvid": bvid,
            "cid": cid,
            "count": items.len(),
            "items": items,
        }))
    }

    pub fn comments(&self, bvid: &str, page: u32, size: u32) -> BiliResult<Value> {
        let (aid, bvid_resolved) = self.resolve_aid(bvid)?;
        let url = format!(
            "{API_BASE}/x/v2/reply?type=1&oid={aid}&pn={}&ps={}&sort=1",
            page.max(1),
            size.clamp(1, 50)
        );
        let data = self.client.get_json(&url, "comments")?;
        let items = data
            .pointer("/data/replies")
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .map(|row| {
                        let message = as_str(&row["content"]["message"]);
                        json!({
                            "rpid": as_i64(&row["rpid"]),
                            "uname": as_str(&row["member"]["uname"]),
                            "mid": as_i64(&row["mid"]),
                            "like": as_i64(&row["like"]),
                            "ctime": as_i64(&row["ctime"]),
                            "ctime_text": local_datetime(as_i64(&row["ctime"])),
                            "message": message,
                            "replies": as_i64(&row["rcount"]),
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        Ok(json!({
            "bvid": bvid_resolved,
            "aid": aid,
            "page": page,
            "total": as_i64(&data["data"]["page"]["count"]),
            "items": items,
        }))
    }

    /// Write interaction. `action` ∈ like / coin / fav / follow / share / unfollow / comment / reply.
    pub fn interact(
        &self,
        action: &str,
        bvid: &str,
        value: &str,
        folder_id: Option<i64>,
        root: Option<i64>,
        parent: Option<i64>,
    ) -> BiliResult<Value> {
        self.client.require_csrf("interact")?;
        match action {
            "like" => {
                let (aid, bvid) = self.resolve_aid(bvid)?;
                let data = self.client.post_form(
                    &format!("{API_BASE}/x/web-interface/archive/like"),
                    &[
                        ("bvid", bvid.clone()),
                        ("like", "1".to_string()),
                        ("csrf", self.client.csrf.clone()),
                    ],
                    "interact",
                )?;
                Ok(
                    json!({"action": "like", "bvid": bvid, "aid": aid, "upstream": data.get("data").cloned()}),
                )
            }
            "coin" => {
                let count = value.parse::<u32>().unwrap_or(1).clamp(1, 2);
                let (aid, bvid) = self.resolve_aid(bvid)?;
                let data = self.client.post_form(
                    &format!("{API_BASE}/x/web-interface/coin/add"),
                    &[
                        ("bvid", bvid.clone()),
                        ("multiply", count.to_string()),
                        ("select_like", "0".to_string()),
                        ("csrf", self.client.csrf.clone()),
                    ],
                    "interact",
                )?;
                Ok(
                    json!({"action": "coin", "bvid": bvid, "aid": aid, "multiply": count, "upstream": data.get("data").cloned()}),
                )
            }
            "fav" => {
                let (aid, bvid) = self.resolve_aid(bvid)?;
                let folder = match folder_id {
                    Some(id) => id,
                    None => self.default_fav_folder()?,
                };
                let data = self.client.post_form(
                    &format!("{API_BASE}/x/v3/fav/resource/deal"),
                    &[
                        ("rid", aid.to_string()),
                        ("type", "2".to_string()),
                        ("add_media_ids", folder.to_string()),
                        ("csrf", self.client.csrf.clone()),
                    ],
                    "interact",
                )?;
                Ok(
                    json!({"action": "fav", "bvid": bvid, "aid": aid, "folder_id": folder, "upstream": data.get("data").cloned()}),
                )
            }
            "share" => {
                let (aid, bvid) = self.resolve_aid(bvid)?;
                let data = self.client.post_form(
                    &format!("{API_BASE}/x/web-interface/share/add"),
                    &[
                        ("aid", aid.to_string()),
                        ("bvid", bvid.clone()),
                        ("jsonp", "jsonp".to_string()),
                        ("csrf", self.client.csrf.clone()),
                    ],
                    "interact",
                )?;
                Ok(json!({"action": "share", "bvid": bvid, "aid": aid, "upstream": data.get("data").cloned()}))
            }
            "follow" | "unfollow" => {
                let mid = if !value.is_empty() {
                    value.parse::<i64>().unwrap_or(0)
                } else {
                    as_i64(&self.video(bvid)?["owner"]["mid"])
                };
                if mid <= 0 {
                    return Err(BiliError::usage("关注/取关需要 --uid"));
                }
                let act = if action == "follow" { "1" } else { "2" };
                let data = self.client.post_form(
                    &format!("{API_BASE}/x/relation/modify"),
                    &[
                        ("fid", mid.to_string()),
                        ("act", act.to_string()),
                        ("re_src", "11".to_string()),
                        ("csrf", self.client.csrf.clone()),
                    ],
                    "interact",
                )?;
                Ok(json!({"action": action, "mid": mid, "upstream": data.get("data").cloned()}))
            }
            "comment" | "reply" => {
                let message = value.trim();
                if message.is_empty() {
                    return Err(BiliError::usage("评论内容不能为空"));
                }
                if message.chars().count() > 1000 {
                    return Err(BiliError::usage("评论超过 1000 字上限"));
                }
                let (aid, bvid) = self.resolve_aid(bvid)?;
                let mut form: Vec<(&str, String)> = vec![
                    ("oid", aid.to_string()),
                    ("type", "1".to_string()),
                    ("message", message.to_string()),
                    ("csrf", self.client.csrf.clone()),
                ];
                if action == "reply" {
                    let root_id = root.or(parent).unwrap_or(0);
                    if root_id <= 0 {
                        return Err(BiliError::usage("回复评论需要 --root 或 --parent"));
                    }
                    form.push(("root", root_id.to_string()));
                    form.push(("parent", parent.unwrap_or(root_id).to_string()));
                }
                let data = self.client.post_form(
                    &format!("{API_BASE}/x/v2/reply/add"),
                    &form,
                    "interact",
                )?;
                Ok(json!({
                    "action": action,
                    "bvid": bvid,
                    "aid": aid,
                    "root": root,
                    "parent": parent,
                    "rpid": data.pointer("/data/rpid").cloned(),
                    "upstream": data.get("data").cloned()
                }))
            }
            other => Err(BiliError::usage(format!("未知互动动作: {other}"))),
        }
    }

    fn default_fav_folder(&self) -> BiliResult<i64> {
        let mid = self.mid()?;
        let data = self.client.get_json(
            &format!("{API_BASE}/x/v3/fav/folder/created/list-all?up_mid={mid}"),
            "interact",
        )?;
        let folder = data
            .pointer("/data/list/0/id")
            .map(as_i64)
            .filter(|id| *id > 0)
            .ok_or_else(|| BiliError::risk("没有可用的默认收藏夹，请先创建收藏夹", "interact"))?;
        Ok(folder)
    }

    /// Current UID from cookies (falls back to the nav endpoint).
    pub fn mid(&self) -> BiliResult<i64> {
        let from_nav = as_i64(&self.raw_nav()?["data"]["mid"]);
        if from_nav > 0 {
            return Ok(from_nav);
        }
        Err(BiliError::not_logged_in("auth"))
    }

    pub fn resolve_cid(&self, bvid: &str, cid: Option<i64>) -> BiliResult<(String, i64)> {
        let info = self.video(bvid)?;
        let resolved_bvid = as_str(&info["bvid"]);
        let resolved_cid = cid.unwrap_or_else(|| as_i64(&info["cid"]));
        if resolved_cid <= 0 {
            return Err(BiliError::not_found("无法解析 cid", "video"));
        }
        Ok((resolved_bvid, resolved_cid))
    }

    pub fn resolve_aid(&self, bvid: &str) -> BiliResult<(i64, String)> {
        let info = self.video(bvid)?;
        let aid = as_i64(&info["aid"]);
        if aid <= 0 {
            return Err(BiliError::not_found("无法解析 aid", "video"));
        }
        Ok((aid, as_str(&info["bvid"])))
    }

    pub fn doctor(&self) -> Value {
        let creds = load_credentials(&self.paths);
        let ffmpeg = crate::frames::ffmpeg_available();
        json!({
            "version": env!("CARGO_PKG_VERSION"),
            "data_dir": self.paths.root.to_string_lossy(),
            "cookie_present": creds.is_logged_in(),
            "cookie": crate::store::mask_cookie(&creds.cookie_header()),
            "ffmpeg": ffmpeg,
            "now": now_unix(),
            "dry_run": std::env::var("BILI_DRY_RUN").ok().as_deref() == Some("1"),
        })
    }
}

fn decode_danmaku(bytes: &[u8]) -> BiliResult<String> {
    if let Ok(text) = std::str::from_utf8(bytes) {
        if text.trim_start().starts_with('<') {
            return Ok(text.to_string());
        }
    }
    // Bilibili serves `list.so` as raw deflate (sometimes zlib-wrapped).
    let mut decoded = Vec::new();
    {
        let mut decoder = flate2::read::DeflateDecoder::new(bytes);
        if decoder.read_to_end(&mut decoded).is_ok() && !decoded.is_empty() {
            return Ok(String::from_utf8_lossy(&decoded).to_string());
        }
    }
    decoded.clear();
    {
        let mut decoder = flate2::read::ZlibDecoder::new(bytes);
        if decoder.read_to_end(&mut decoded).is_ok() && !decoded.is_empty() {
            return Ok(String::from_utf8_lossy(&decoded).to_string());
        }
    }
    Ok(String::from_utf8_lossy(bytes).to_string())
}

/// Extract `<d p="...">text</d>` rows.
fn parse_danmaku_xml(xml: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<d p=\"") {
        let after = &rest[start + 6..];
        let Some(quote) = after.find('"') else { break };
        let params = after[..quote].to_string();
        let Some(body_start) = after[quote..].find('>') else {
            break;
        };
        let body = &after[quote + body_start + 1..];
        let Some(body_end) = body.find("</d>") else {
            break;
        };
        let text = crate::util::html_unescape(body[..body_end].trim());
        out.push((params, text));
        rest = &body[body_end + 4..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_danmaku_xml_rows() {
        let xml = r#"<i><d p="12.5,1,25,16777215,1700000000,0,abc,1">你好 &amp; 再见</d><d p="13,5,18,255,1,0,d,2">第二条</d></i>"#;
        let rows = parse_danmaku_xml(xml);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].1, "你好 & 再见");
        assert_eq!(rows[1].1, "第二条");
    }
}
