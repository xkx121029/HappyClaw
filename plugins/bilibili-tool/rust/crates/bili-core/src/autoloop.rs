//! Autonomous interaction loop: config, state, planner and bounded runner.
//!
//! One `tick` performs at most one action, chosen in this order:
//! DM auto-reply → content video cycle (watch / like / fav / coin / comment) →
//! dynamic post → configured DM sends → staged upload commits.
//!
//! Safety rails: every write requires `--confirm` (unless `--dry-run`), daily
//! caps are clamped, repeated actions are de-duplicated, and risk-control /
//! login errors stop the loop and persist `stopped_reason`.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::api::Api;
use crate::error::{BiliError, BiliResult, CODE_NOT_LOGGED_IN, CODE_RISK};
use crate::llm::{self, ModelConfig};
use crate::social;
use crate::store::write_atomic;
use crate::upload;
use crate::util::{as_i64, as_str, local_date, local_datetime, now_unix, one_line};

const CONTENT_ACTIONS: [&str; 5] = ["watch", "like", "fav", "coin", "comment"];
const LIMIT_ACTIONS: [&str; 9] = [
    "watch", "like", "fav", "coin", "comment", "dynamic", "dm", "dm_reply", "upload",
];
const CONFIG_KEYS: [&str; 15] = [
    "enabled",
    "actions",
    "feed_source",
    "keywords",
    "daily_limits",
    "watch_seconds",
    "min_interval_seconds",
    "comment_templates",
    "dynamic_templates",
    "dm_auto_reply",
    "dm_targets",
    "pending_stages",
    "coin_count",
    "schedule",
    "model",
];
const MAX_RECENT: usize = 60;
const MAX_SEEN: usize = 2000;

fn default_actions() -> Vec<String> {
    CONTENT_ACTIONS.iter().map(|item| item.to_string()).collect()
}

fn default_feed_source() -> String {
    "rcmd".to_string()
}

fn default_watch_seconds() -> i64 {
    30
}

fn default_min_interval() -> i64 {
    8
}

fn default_coin_count() -> u32 {
    1
}

fn default_limit(action: &str) -> u32 {
    match action {
        "watch" => 30,
        "like" => 20,
        "fav" => 10,
        "coin" => 5,
        "comment" => 5,
        "dynamic" => 2,
        "dm" => 10,
        "dm_reply" => 10,
        "upload" => 1,
        _ => 10,
    }
}

fn max_limit(action: &str) -> u32 {
    match action {
        "watch" => 100,
        "like" => 100,
        "fav" => 50,
        "coin" => 20,
        "comment" => 20,
        "dynamic" => 10,
        "dm" => 50,
        "dm_reply" => 50,
        "upload" => 5,
        _ => 20,
    }
}

fn default_limits() -> BTreeMap<String, u32> {
    LIMIT_ACTIONS
        .iter()
        .map(|action| (action.to_string(), default_limit(action)))
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DmAutoReply {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub default_reply: String,
    #[serde(default)]
    pub rules: Vec<DmRule>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DmRule {
    #[serde(default)]
    pub keyword: String,
    #[serde(default)]
    pub reply: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DmTarget {
    #[serde(default)]
    pub mid: i64,
    #[serde(default)]
    pub text: String,
}

/// A daily active window in local time (UTC+8). `start > end` wraps midnight.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct TimeWindow {
    #[serde(default)]
    pub start: String,
    #[serde(default)]
    pub end: String,
}

/// Working hours: weekdays (1 = Monday … 7 = Sunday, empty = every day) plus
/// one or more time windows. Disabled means "always active".
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WorkSchedule {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub weekdays: Vec<u8>,
    #[serde(default)]
    pub windows: Vec<TimeWindow>,
}

const TZ_OFFSET: i64 = 8 * 3600;

fn parse_hhmm(text: &str) -> Option<i64> {
    let (hour, minute) = text.trim().split_once(':')?;
    let hour: i64 = hour.trim().parse().ok()?;
    let minute: i64 = minute.trim().parse().ok()?;
    if !(0..24).contains(&hour) || !(0..60).contains(&minute) {
        return None;
    }
    Some(hour * 60 + minute)
}

fn format_hhmm(minutes: i64) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// Local minutes since midnight and ISO weekday (1 = Monday).
fn local_parts(now: i64) -> (i64, i64, u8) {
    let shifted = now + TZ_OFFSET;
    let day = shifted.div_euclid(86_400);
    let minutes = shifted.rem_euclid(86_400) / 60;
    let weekday = ((day + 3).rem_euclid(7) + 1) as u8;
    (day, minutes, weekday)
}

impl WorkSchedule {
    pub fn normalize(&mut self) {
        let mut weekdays: Vec<u8> = self
            .weekdays
            .iter()
            .copied()
            .filter(|day| (1..=7).contains(day))
            .collect();
        weekdays.sort_unstable();
        weekdays.dedup();
        self.weekdays = weekdays;
        let mut windows = Vec::new();
        for window in &self.windows {
            let (Some(start), Some(end)) = (parse_hhmm(&window.start), parse_hhmm(&window.end))
            else {
                continue;
            };
            if start == end {
                continue;
            }
            let normalized = TimeWindow {
                start: format_hhmm(start),
                end: format_hhmm(end),
            };
            if !windows.contains(&normalized) {
                windows.push(normalized);
            }
            if windows.len() >= 6 {
                break;
            }
        }
        self.windows = windows;
    }

    /// Whether `now` falls inside an enabled window on an active weekday.
    pub fn contains(&self, now: i64) -> bool {
        if !self.enabled || self.windows.is_empty() {
            return true;
        }
        let (_, minutes, weekday) = local_parts(now);
        if !self.weekdays.is_empty() && !self.weekdays.contains(&weekday) {
            return false;
        }
        self.windows.iter().any(|window| {
            let (Some(start), Some(end)) = (parse_hhmm(&window.start), parse_hhmm(&window.end))
            else {
                return false;
            };
            if start < end {
                minutes >= start && minutes < end
            } else {
                minutes >= start || minutes < end
            }
        })
    }

    /// Next window opening time (local datetime text) if currently outside.
    pub fn next_open(&self, now: i64) -> Option<String> {
        if self.contains(now) {
            return None;
        }
        let (today, minutes, _) = local_parts(now);
        let now_local_seconds = today * 86_400 + minutes * 60 + (now + TZ_OFFSET).rem_euclid(60);
        let mut best: Option<i64> = None;
        for offset in 0..8 {
            let day = today + offset;
            let weekday = ((day + 3).rem_euclid(7) + 1) as u8;
            if !self.weekdays.is_empty() && !self.weekdays.contains(&weekday) {
                continue;
            }
            for window in &self.windows {
                let Some(start) = parse_hhmm(&window.start) else {
                    continue;
                };
                let candidate = day * 86_400 + start * 60;
                if candidate > now_local_seconds && best.map(|cur| candidate < cur).unwrap_or(true) {
                    best = Some(candidate);
                }
            }
            if best.is_some() {
                break;
            }
        }
        best.map(|local_seconds| local_datetime(local_seconds - TZ_OFFSET))
    }

    pub fn label(&self) -> String {
        if !self.enabled || self.windows.is_empty() {
            return "全天".to_string();
        }
        let days = if self.weekdays.is_empty() {
            "每天".to_string()
        } else {
            let names = ["一", "二", "三", "四", "五", "六", "日"];
            let mut out = String::from("周");
            for (index, day) in self.weekdays.iter().enumerate() {
                if index > 0 {
                    out.push('、');
                }
                out.push_str(names[(*day - 1) as usize]);
            }
            out
        };
        let windows = self
            .windows
            .iter()
            .map(|window| format!("{}-{}", window.start, window.end))
            .collect::<Vec<_>>()
            .join(" / ");
        format!("{days} {windows}")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoopConfig {
    /// True while the plugin daemon runner should keep stepping the loop.
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_actions")]
    pub actions: Vec<String>,
    #[serde(default = "default_feed_source")]
    pub feed_source: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default = "default_limits")]
    pub daily_limits: BTreeMap<String, u32>,
    #[serde(default = "default_watch_seconds")]
    pub watch_seconds: i64,
    #[serde(default = "default_min_interval")]
    pub min_interval_seconds: i64,
    #[serde(default)]
    pub comment_templates: Vec<String>,
    #[serde(default)]
    pub dynamic_templates: Vec<String>,
    #[serde(default)]
    pub dm_auto_reply: DmAutoReply,
    #[serde(default)]
    pub dm_targets: Vec<DmTarget>,
    #[serde(default)]
    pub pending_stages: Vec<String>,
    #[serde(default = "default_coin_count")]
    pub coin_count: u32,
    #[serde(default)]
    pub schedule: WorkSchedule,
    #[serde(default)]
    pub model: ModelConfig,
}

impl Default for LoopConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            actions: default_actions(),
            feed_source: default_feed_source(),
            keywords: Vec::new(),
            daily_limits: default_limits(),
            watch_seconds: default_watch_seconds(),
            min_interval_seconds: default_min_interval(),
            comment_templates: Vec::new(),
            dynamic_templates: Vec::new(),
            dm_auto_reply: DmAutoReply::default(),
            dm_targets: Vec::new(),
            pending_stages: Vec::new(),
            coin_count: default_coin_count(),
            schedule: WorkSchedule::default(),
            model: ModelConfig::default(),
        }
    }
}

fn clean_list(items: &[String], max_items: usize, max_chars: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in items {
        let cleaned: String = item.trim().chars().take(max_chars).collect();
        if cleaned.is_empty() || out.contains(&cleaned) {
            continue;
        }
        out.push(cleaned);
        if out.len() >= max_items {
            break;
        }
    }
    out
}

impl LoopConfig {
    /// Drop unknown values and clamp numbers so a bad config can never flood.
    pub fn normalize(&mut self) {
        let mut actions = Vec::new();
        for action in &self.actions {
            let action = action.trim().to_ascii_lowercase();
            if CONTENT_ACTIONS.contains(&action.as_str()) && !actions.contains(&action) {
                actions.push(action);
            }
        }
        self.actions = actions;
        self.feed_source = match self.feed_source.trim().to_ascii_lowercase().as_str() {
            "popular" => "popular".to_string(),
            "search" => "search".to_string(),
            _ => "rcmd".to_string(),
        };
        self.keywords = clean_list(&self.keywords, 20, 60);
        if self.feed_source == "search" && self.keywords.is_empty() {
            self.feed_source = "rcmd".to_string();
        }
        self.watch_seconds = self.watch_seconds.clamp(1, 600);
        self.min_interval_seconds = self.min_interval_seconds.clamp(0, 600);
        self.coin_count = self.coin_count.clamp(1, 2);
        let mut limits = BTreeMap::new();
        for action in LIMIT_ACTIONS {
            let value = self
                .daily_limits
                .get(action)
                .copied()
                .unwrap_or_else(|| default_limit(action));
            limits.insert(action.to_string(), value.min(max_limit(action)));
        }
        self.daily_limits = limits;
        self.comment_templates = clean_list(&self.comment_templates, 20, 1000);
        self.dynamic_templates = clean_list(&self.dynamic_templates, 20, 2000);
        self.dm_auto_reply.default_reply = self
            .dm_auto_reply
            .default_reply
            .trim()
            .chars()
            .take(500)
            .collect();
        let mut rules = Vec::new();
        for rule in &self.dm_auto_reply.rules {
            let keyword: String = rule.keyword.trim().chars().take(60).collect();
            let reply: String = rule.reply.trim().chars().take(500).collect();
            if keyword.is_empty() || reply.is_empty() {
                continue;
            }
            rules.push(DmRule { keyword, reply });
            if rules.len() >= 50 {
                break;
            }
        }
        self.dm_auto_reply.rules = rules;
        let mut targets = Vec::new();
        for target in &self.dm_targets {
            let text: String = target.text.trim().chars().take(500).collect();
            if target.mid <= 0
                || text.is_empty()
                || targets.iter().any(|item: &DmTarget| item.mid == target.mid)
            {
                continue;
            }
            targets.push(DmTarget {
                mid: target.mid,
                text,
            });
            if targets.len() >= 50 {
                break;
            }
        }
        self.dm_targets = targets;
        self.pending_stages = clean_list(&self.pending_stages, 20, 80);
        self.schedule.normalize();
        self.model.normalize();
    }

    pub fn effective_limits(&self) -> BTreeMap<String, u32> {
        let mut limits = BTreeMap::new();
        for action in LIMIT_ACTIONS {
            let value = self
                .daily_limits
                .get(action)
                .copied()
                .unwrap_or_else(|| default_limit(action));
            limits.insert(action.to_string(), value.min(max_limit(action)));
        }
        limits
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct CurrentVideo {
    #[serde(default)]
    pub bvid: String,
    #[serde(default)]
    pub aid: i64,
    #[serde(default)]
    pub cid: i64,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub mid: i64,
    #[serde(default)]
    pub duration: i64,
    #[serde(default)]
    pub done: Vec<String>,
    /// True once the work model has planned this video (even if the plan is empty).
    #[serde(default)]
    pub ai_planned: bool,
    #[serde(default)]
    pub ai_plan: Vec<String>,
    #[serde(default)]
    pub ai_watch_seconds: i64,
    #[serde(default)]
    pub ai_coin: u32,
    #[serde(default)]
    pub ai_comment: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LoopState {
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub counters: BTreeMap<String, u32>,
    #[serde(default)]
    pub seen: Vec<String>,
    #[serde(default)]
    pub current: Option<CurrentVideo>,
    #[serde(default)]
    pub recent: Vec<Value>,
    #[serde(default)]
    pub last_action_at: i64,
    #[serde(default)]
    pub risk_streak: u32,
    #[serde(default)]
    pub stopped_reason: String,
    #[serde(default)]
    pub template_idx: BTreeMap<String, u32>,
    #[serde(default)]
    pub dm_replied: Vec<String>,
    #[serde(default)]
    pub sent_keys: Vec<String>,
    #[serde(default)]
    pub uploaded_stages: Vec<String>,
    #[serde(default)]
    pub feed_cursor: u32,
}

fn config_path(api: &Api) -> PathBuf {
    api.paths.loop_dir().join("config.json")
}

fn state_path(api: &Api) -> PathBuf {
    api.paths.loop_dir().join("state.json")
}

fn log_path(api: &Api) -> PathBuf {
    api.paths.loop_dir().join("activity.log")
}

pub fn load_config(api: &Api) -> LoopConfig {
    let mut config = fs::read_to_string(config_path(api))
        .ok()
        .and_then(|text| serde_json::from_str::<LoopConfig>(&text).ok())
        .unwrap_or_default();
    config.normalize();
    config
}

pub fn save_config(api: &Api, config: &LoopConfig) -> BiliResult<()> {
    write_atomic(&config_path(api), &serde_json::to_vec_pretty(config)?)
}

fn load_state(api: &Api) -> LoopState {
    fs::read_to_string(state_path(api))
        .ok()
        .and_then(|text| serde_json::from_str::<LoopState>(&text).ok())
        .unwrap_or_default()
}

fn save_state(api: &Api, state: &LoopState) -> BiliResult<()> {
    write_atomic(&state_path(api), &serde_json::to_vec_pretty(state)?)
}

/// Reset daily counters once the local date (UTC+8) changes.
pub fn rollover(state: &mut LoopState, now: i64) {
    let today = local_date(now);
    if state.date != today {
        state.date = today;
        state.counters.clear();
        state.sent_keys.clear();
        state.dm_replied.clear();
        state.stopped_reason.clear();
        state.risk_streak = 0;
    }
}

fn remaining(limits: &BTreeMap<String, u32>, state: &LoopState, action: &str) -> u32 {
    limits
        .get(action)
        .copied()
        .unwrap_or(0)
        .saturating_sub(state.counters.get(action).copied().unwrap_or(0))
}

fn bump_counter(state: &mut LoopState, action: &str) {
    *state.counters.entry(action.to_string()).or_insert(0) += 1;
}

fn truncate_vec(items: &mut Vec<String>, max: usize) {
    if items.len() > max {
        let overflow = items.len() - max;
        items.drain(0..overflow);
    }
}

fn mark_seen(state: &mut LoopState, bvid: &str) {
    if bvid.is_empty() {
        return;
    }
    state.seen.retain(|item| item != bvid);
    state.seen.insert(0, bvid.to_string());
    state.seen.truncate(MAX_SEEN);
}

fn render_template(template: &str, video: &CurrentVideo) -> String {
    template
        .replace("{title}", &video.title)
        .replace("{author}", &video.author)
        .replace("{bvid}", &video.bvid)
}

fn render_simple(template: &str, date: &str) -> String {
    template.replace("{date}", date)
}

fn pick_template(templates: &[String], state: &mut LoopState, key: &str) -> Option<String> {
    if templates.is_empty() {
        return None;
    }
    let index = state.template_idx.get(key).copied().unwrap_or(0) as usize % templates.len();
    state.template_idx.insert(key.to_string(), (index + 1) as u32);
    Some(templates[index].clone())
}

fn match_reply(auto: &DmAutoReply, incoming: &str) -> Option<String> {
    let text = incoming.trim();
    if text.is_empty() {
        return None;
    }
    for rule in &auto.rules {
        if !rule.keyword.is_empty() && text.contains(&rule.keyword) {
            return Some(rule.reply.clone());
        }
    }
    if auto.default_reply.is_empty() {
        None
    } else {
        Some(auto.default_reply.clone())
    }
}

fn content_actions(config: &LoopConfig) -> Vec<String> {
    config
        .actions
        .iter()
        .filter(|action| CONTENT_ACTIONS.contains(&action.as_str()))
        .filter(|action| {
            action.as_str() != "comment"
                || !config.comment_templates.is_empty()
                || config.model.ready()
        })
        .cloned()
        .collect()
}

fn record(
    api: &Api,
    state: &mut LoopState,
    action: &str,
    ok: bool,
    target: &str,
    message: &str,
    now: i64,
) {
    let entry = json!({
        "at": now,
        "at_text": local_datetime(now),
        "action": action,
        "ok": ok,
        "target": target,
        "message": one_line(message, 160),
    });
    state.recent.insert(0, entry.clone());
    state.recent.truncate(MAX_RECENT);
    state.last_action_at = now;
    append_log(api, &entry);
}

fn append_log(api: &Api, entry: &Value) {
    let path = log_path(api);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(meta) = fs::metadata(&path) {
        if meta.len() > 1024 * 1024 {
            let _ = fs::remove_file(&path);
        }
    }
    let status = if entry["ok"].as_bool() == Some(true) {
        "OK"
    } else {
        "FAIL"
    };
    let line = format!(
        "{} [{}] {} {} {}\n",
        as_str(&entry["at_text"]),
        as_str(&entry["action"]),
        status,
        as_str(&entry["target"]),
        as_str(&entry["message"])
    );
    if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = file.write_all(line.as_bytes());
    }
}

fn read_log_tail(api: &Api, limit: usize) -> Vec<String> {
    let Ok(text) = fs::read_to_string(log_path(api)) else {
        return Vec::new();
    };
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    if lines.len() > limit {
        lines.drain(0..lines.len() - limit);
    }
    lines
}

fn fail_outcome(
    api: &Api,
    state: &mut LoopState,
    action: &str,
    target: &str,
    err: BiliError,
    now: i64,
) -> Value {
    let fatal = err.code == CODE_RISK || err.code == CODE_NOT_LOGGED_IN;
    if fatal {
        state.risk_streak = state.risk_streak.saturating_add(1);
        state.stopped_reason = format!("{}: {}", err.code, err.message);
    }
    record(api, state, action, false, target, &err.message, now);
    json!({
        "executed": false,
        "action": action,
        "ok": false,
        "stopped": fatal,
        "stopped_reason": state.stopped_reason.clone(),
        "error": err.to_json(),
    })
}

fn status_summary(state: &LoopState) -> Value {
    json!({
        "date": state.date,
        "counters": state.counters,
        "current": state.current,
        "last_action_at": state.last_action_at,
        "stopped_reason": state.stopped_reason,
        "risk_streak": state.risk_streak,
    })
}

fn redact_config(mut config: LoopConfig) -> Value {
    let key_set = !config.model.resolved_api_key().is_empty();
    config.model.api_key.clear();
    let mut value = serde_json::to_value(&config).unwrap_or(Value::Null);
    if let Some(model) = value.get_mut("model").and_then(Value::as_object_mut) {
        model.insert("api_key_set".to_string(), json!(key_set));
    }
    value
}

/// Current config, effective limits and persisted loop state.
pub fn status(api: &Api) -> BiliResult<Value> {
    let config = load_config(api);
    let mut state = load_state(api);
    let now = now_unix();
    rollover(&mut state, now);
    let limits = config.effective_limits();
    let in_schedule = config.schedule.contains(now);
    let next_open = config.schedule.next_open(now);
    let schedule_label = config.schedule.label();
    let model_ready = config.model.ready();
    let model_name = config.model.model.clone();
    let mut remaining_map = serde_json::Map::new();
    for action in LIMIT_ACTIONS {
        remaining_map.insert(
            action.to_string(),
            json!(remaining(&limits, &state, action)),
        );
    }
    Ok(json!({
        "date": state.date,
        "now": now,
        "cookie_present": crate::store::load_credentials(&api.paths).is_logged_in(),
        "config": redact_config(config),
        "limits": limits,
        "counters": state.counters,
        "remaining": remaining_map,
        "current": state.current,
        "last_action_at": state.last_action_at,
        "last_action_text": if state.last_action_at > 0 { local_datetime(state.last_action_at) } else { String::new() },
        "stopped_reason": state.stopped_reason,
        "risk_streak": state.risk_streak,
        "in_schedule": in_schedule,
        "next_open": next_open,
        "schedule_label": schedule_label,
        "model_ready": model_ready,
        "model_name": model_name,
        "recent": state.recent.iter().take(20).cloned().collect::<Vec<_>>(),
        "log_tail": read_log_tail(api, 20),
    }))
}

pub fn config_view(api: &Api) -> BiliResult<Value> {
    let config = load_config(api);
    let limits = config.effective_limits();
    let model_ready = config.model.ready();
    let model_name = config.model.model.clone();
    Ok(json!({
        "config": redact_config(config),
        "limits": limits,
        "model_ready": model_ready,
        "model_name": model_name,
    }))
}

/// Merge a JSON object (inline or a file path) into the stored config.
pub fn set_config(api: &Api, payload: &str) -> BiliResult<Value> {
    let text = payload.trim();
    if text.is_empty() {
        return Err(BiliError::usage("配置 JSON 不能为空"));
    }
    let raw = if text.starts_with('{') {
        text.to_string()
    } else {
        fs::read_to_string(text)
            .map_err(|err| BiliError::usage(format!("读取配置文件失败: {err}")))?
    };
    let raw = raw.trim_start_matches('\u{feff}');
    let patch: Value = serde_json::from_str(raw)
        .map_err(|err| BiliError::usage(format!("配置 JSON 解析失败: {err}")))?;
    let patch = patch
        .as_object()
        .ok_or_else(|| BiliError::usage("配置必须是 JSON 对象"))?;
    let existing_key = load_config(api).model.api_key;
    let mut current = serde_json::to_value(load_config(api))?;
    let mut ignored = Vec::new();
    if let Some(target) = current.as_object_mut() {
        for (key, value) in patch {
            if !CONFIG_KEYS.contains(&key.as_str()) {
                ignored.push(key.clone());
                continue;
            }
            if key == "model" {
                if let (Some(target_model), Some(patch_model)) = (
                    target.get_mut("model").and_then(Value::as_object_mut),
                    value.as_object(),
                ) {
                    for (model_key, model_value) in patch_model {
                        target_model.insert(model_key.clone(), model_value.clone());
                    }
                    continue;
                }
            }
            target.insert(key.clone(), value.clone());
        }
    }
    let mut config: LoopConfig = serde_json::from_value(current)
        .map_err(|err| BiliError::usage(format!("配置字段不合法: {err}")))?;
    if config.model.api_key.trim().is_empty() {
        // Blank field in the UI keeps the stored key instead of wiping it.
        config.model.api_key = existing_key;
    }
    config.normalize();
    save_config(api, &config)?;
    let limits = config.effective_limits();
    let model_ready = config.model.ready();
    let model_name = config.model.model.clone();
    Ok(json!({
        "config": redact_config(config),
        "limits": limits,
        "ignored": ignored,
        "model_ready": model_ready,
        "model_name": model_name,
    }))
}

/// Clear counters / seen state / everything.
pub fn reset(api: &Api, what: &str) -> BiliResult<Value> {
    let mut state = load_state(api);
    match what {
        "all" => state = LoopState::default(),
        "counters" => {
            state.counters.clear();
            state.stopped_reason.clear();
            state.risk_streak = 0;
        }
        "seen" => {
            state.seen.clear();
            state.current = None;
            state.dm_replied.clear();
            state.sent_keys.clear();
            state.uploaded_stages.clear();
        }
        "stop" => {
            state.stopped_reason.clear();
            state.risk_streak = 0;
        }
        other => {
            return Err(BiliError::usage(format!(
                "未知重置范围: {other}（counters / seen / stop / all）"
            )))
        }
    }
    state.date = local_date(now_unix());
    save_state(api, &state)?;
    Ok(json!({ "reset": what, "state": status_summary(&state) }))
}

fn plan_detail(
    config: &LoopConfig,
    state: &mut LoopState,
    video: &CurrentVideo,
    action: &str,
) -> Value {
    match action {
        "watch" => json!({ "seconds": watch_seconds_for(config, video) }),
        "coin" => json!({ "count": coin_count_for(config, video) }),
        "comment" => {
            let text = comment_text_for(config, state, video).unwrap_or_default();
            json!({ "text": text })
        }
        _ => json!({}),
    }
}

fn watch_seconds_for(config: &LoopConfig, video: &CurrentVideo) -> i64 {
    if video.ai_planned && video.ai_watch_seconds > 0 {
        video.ai_watch_seconds
    } else {
        config.watch_seconds
    }
}

fn coin_count_for(config: &LoopConfig, video: &CurrentVideo) -> u32 {
    if video.ai_planned && video.ai_coin > 0 {
        video.ai_coin
    } else {
        config.coin_count
    }
}

fn comment_text_for(
    config: &LoopConfig,
    state: &mut LoopState,
    video: &CurrentVideo,
) -> Option<String> {
    if video.ai_planned && !video.ai_comment.trim().is_empty() {
        return Some(video.ai_comment.trim().to_string());
    }
    let template = pick_template(&config.comment_templates, state, "comment")?;
    Some(render_template(&template, video))
}

fn execute_content(
    api: &Api,
    config: &LoopConfig,
    state: &mut LoopState,
    video: &CurrentVideo,
    action: &str,
) -> BiliResult<Value> {
    match action {
        "watch" => social::watch(
            api,
            &video.bvid,
            Some(video.cid),
            watch_seconds_for(config, video),
        ),
        "like" => api.interact("like", &video.bvid, "", None, None, None),
        "fav" => api.interact("fav", &video.bvid, "", None, None, None),
        "coin" => api.interact(
            "coin",
            &video.bvid,
            &coin_count_for(config, video).to_string(),
            None,
            None,
            None,
        ),
        "comment" => {
            let text = if video.ai_planned && !video.ai_comment.trim().is_empty() {
                video.ai_comment.trim().to_string()
            } else {
                let template = pick_template(&config.comment_templates, state, "comment")
                    .ok_or_else(|| BiliError::usage("评论模板为空"))?;
                render_template(&template, video)
            };
            api.interact("comment", &video.bvid, &text, None, None, None)
        }
        other => Err(BiliError::usage(format!("未知内容动作: {other}"))),
    }
}

fn actions_for_video(config: &LoopConfig, video: &CurrentVideo) -> Vec<String> {
    let base = content_actions(config);
    if video.ai_planned {
        base.into_iter()
            .filter(|action| video.ai_plan.contains(action))
            .collect()
    } else {
        base
    }
}

fn pick_video(
    api: &Api,
    config: &LoopConfig,
    state: &mut LoopState,
) -> BiliResult<Option<CurrentVideo>> {
    let items: Vec<Value> = match config.feed_source.as_str() {
        "search" if !config.keywords.is_empty() => {
            let index = state.feed_cursor as usize % config.keywords.len();
            state.feed_cursor = state.feed_cursor.wrapping_add(1);
            let keyword = config.keywords[index].clone();
            let data = api.search(&keyword, 1, 20, "pubdate")?;
            data["items"].as_array().cloned().unwrap_or_default()
        }
        "popular" => {
            let data = social::feed(api, "popular", 20)?;
            data["items"].as_array().cloned().unwrap_or_default()
        }
        _ => {
            let data = social::feed(api, "rcmd", 20)?;
            data["items"].as_array().cloned().unwrap_or_default()
        }
    };
    for item in items {
        let bvid = as_str(&item["bvid"]);
        if bvid.is_empty()
            || state.seen.iter().any(|seen| seen == &bvid)
            || state
                .current
                .as_ref()
                .map(|current| current.bvid == bvid)
                .unwrap_or(false)
        {
            continue;
        }
        let mut aid = as_i64(&item["aid"]);
        let mut cid = as_i64(&item["cid"]);
        let mut duration = as_i64(&item["duration"]);
        let mut title = as_str(&item["title"]);
        let mut author = as_str(&item["author"]);
        let mid = as_i64(&item["mid"]);
        if aid <= 0 || cid <= 0 || duration <= 0 {
            let info = api.video(&bvid)?;
            aid = as_i64(&info["aid"]).max(aid);
            cid = as_i64(&info["cid"]).max(cid);
            duration = as_i64(&info["duration"]).max(duration);
            if title.is_empty() {
                title = as_str(&info["title"]);
            }
            if author.is_empty() {
                author = as_str(&info["owner"]["name"]);
            }
        }
        let mut video = CurrentVideo {
            bvid,
            aid,
            cid,
            title,
            author,
            mid,
            duration,
            done: Vec::new(),
            ..Default::default()
        };
        apply_ai_plan(api, config, &mut video);
        return Ok(Some(video));
    }
    Ok(None)
}

fn persona_prefix(model: &ModelConfig) -> String {
    if model.persona.is_empty() {
        "你是一个自然、友善的 B 站用户。".to_string()
    } else {
        format!("你的人设与风格：{}。", model.persona)
    }
}

fn build_video_prompt(api: &Api, video: &CurrentVideo) -> String {
    let mut lines = vec![
        format!("视频 BV 号：{}", video.bvid),
        format!("标题：{}", video.title),
        format!("UP 主：{}（UID {}）", video.author, video.mid),
        format!("时长：{} 秒", video.duration),
    ];
    if let Ok(info) = api.video(&video.bvid) {
        let desc = one_line(&as_str(&info["desc"]), 400);
        if !desc.is_empty() {
            lines.push(format!("简介：{desc}"));
        }
        let stat = &info["stat"];
        lines.push(format!(
            "数据：播放 {}，点赞 {}，评论 {}，弹幕 {}",
            as_i64(&stat["view"]),
            as_i64(&stat["like"]),
            as_i64(&stat["reply"]),
            as_i64(&stat["danmaku"])
        ));
    }
    if let Ok(subtitle) = api.subtitle(&video.bvid, Some(video.cid), "") {
        let text = subtitle["items"]
            .as_array()
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| {
                        let content = as_str(&row["content"]);
                        (!content.is_empty()).then(|| content.to_string())
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .unwrap_or_default();
        if !text.is_empty() {
            lines.push(format!(
                "字幕片段：{}",
                text.chars().take(800).collect::<String>()
            ));
        }
    }
    if let Ok(comments) = api.comments(&video.bvid, 1, 6) {
        let text = comments["items"]
            .as_array()
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| {
                        let message = as_str(&row["message"]);
                        (!message.is_empty()).then(|| one_line(&message, 80))
                    })
                    .collect::<Vec<_>>()
                    .join(" | ")
            })
            .unwrap_or_default();
        if !text.is_empty() {
            lines.push(format!(
                "热门评论：{}",
                text.chars().take(500).collect::<String>()
            ));
        }
    }
    if let Ok(danmaku) = api.danmaku(&video.bvid, Some(video.cid), 12) {
        let text = danmaku["items"]
            .as_array()
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| {
                        let text = as_str(&row["text"]);
                        (!text.is_empty()).then(|| text.to_string())
                    })
                    .collect::<Vec<_>>()
                    .join(" / ")
            })
            .unwrap_or_default();
        if !text.is_empty() {
            lines.push(format!(
                "弹幕样例：{}",
                text.chars().take(300).collect::<String>()
            ));
        }
    }
    lines.join("\n")
}

/// Parse the model's JSON decision into `(plan, watch_seconds, coin, comment)`.
fn parse_video_decision(
    reply: &str,
    config: &LoopConfig,
) -> Option<(Vec<String>, i64, u32, String)> {
    let value = llm::extract_json_object(reply)?;
    let watch = as_i64(&value["watch_seconds"]).clamp(0, config.watch_seconds.max(1));
    let like = value["like"].as_bool().unwrap_or(false);
    let fav = value["fav"].as_bool().unwrap_or(false);
    let coin = as_i64(&value["coin"]).clamp(0, 2) as u32;
    let comment: String = as_str(&value["comment"]).trim().chars().take(1000).collect();
    let mut plan = Vec::new();
    if watch > 0 {
        plan.push("watch".to_string());
    }
    if like {
        plan.push("like".to_string());
    }
    if fav {
        plan.push("fav".to_string());
    }
    if coin > 0 {
        plan.push("coin".to_string());
    }
    if !comment.is_empty() {
        plan.push("comment".to_string());
    }
    Some((plan, watch, coin, comment))
}

fn apply_ai_plan(api: &Api, config: &LoopConfig, video: &mut CurrentVideo) {
    if !config.model.ready() {
        return;
    }
    let system = format!(
        "{}你正在自主浏览 B 站。根据给出的视频信息决定是否观看、点赞、收藏、投币、评论。\n只输出一个 JSON 对象，不要输出任何解释或 markdown：\n{{\"watch_seconds\": 整数(0-{max}), \"like\": true|false, \"fav\": true|false, \"coin\": 0|1|2, \"comment\": \"评论内容，不想评论就填空字符串\"}}\n要求：评论必须贴合视频内容、自然、不重复、不营销、不超过 80 字；拿不准就不评论。",
        persona_prefix(&config.model),
        max = config.watch_seconds.max(1)
    );
    let user = build_video_prompt(api, video);
    match llm::chat(&config.model, &system, &user) {
        Ok(reply) => match parse_video_decision(&reply, config) {
            Some((plan, watch, coin, comment)) => {
                video.ai_planned = true;
                video.ai_plan = plan;
                video.ai_watch_seconds = watch;
                video.ai_coin = coin;
                video.ai_comment = comment;
            }
            None => append_log(
                api,
                &json!({
                    "at_text": local_datetime(now_unix()),
                    "action": "model",
                    "ok": false,
                    "target": video.bvid,
                    "message": "模型返回无法解析，已回退到默认策略",
                }),
            ),
        },
        Err(err) => append_log(
            api,
            &json!({
                "at_text": local_datetime(now_unix()),
                "action": "model",
                "ok": false,
                "target": video.bvid,
                "message": err.message,
            }),
        ),
    }
}

fn generate_dynamic_text(
    config: &LoopConfig,
    state: &LoopState,
    date: &str,
) -> BiliResult<String> {
    let system = format!(
        "{}你正在运营自己的 B 站账号，请写一条简短的动态（纯文本，100 字以内，不要话题标签、不要营销、不要引号）。只输出动态正文。",
        persona_prefix(&config.model)
    );
    let mut user = format!("今天是 {date}。");
    if let Some(video) = state.current.as_ref() {
        user.push_str(&format!("最近在看《{}》（{}）。", video.title, video.author));
    }
    let reply = llm::chat(&config.model, &system, &user)?;
    let text: String = llm::clean_text(&reply).chars().take(2000).collect();
    if text.trim().is_empty() {
        Err(BiliError::internal("模型返回空动态", "model"))
    } else {
        Ok(text.trim().to_string())
    }
}

fn generate_dm_reply(
    config: &LoopConfig,
    talker_id: i64,
    incoming: &str,
) -> BiliResult<String> {
    let system = format!(
        "{}你在 B 站收到一条私信，请以账号主人的口吻简短回复（50 字以内，自然口语，不要暴露自己是 AI）。只输出回复正文。",
        persona_prefix(&config.model)
    );
    let user = format!("对方（UID {talker_id}）说：{incoming}");
    let reply = llm::chat(&config.model, &system, &user)?;
    let text: String = llm::clean_text(&reply).chars().take(500).collect();
    if text.trim().is_empty() {
        Err(BiliError::internal("模型返回空回复", "model"))
    } else {
        Ok(text.trim().to_string())
    }
}

/// Test the configured work model with a tiny round trip.
pub fn model_test(api: &Api) -> BiliResult<Value> {
    let config = load_config(api);
    let model = &config.model;
    if !model.enabled {
        return Err(BiliError::usage(
            "工作模型未启用：请先在自循环页启用并填写 base_url / model / api_key",
        ));
    }
    let system = format!(
        "{}你正在做连通性测试，请用一句简短中文确认收到。",
        persona_prefix(model)
    );
    let reply = llm::chat(model, &system, "模型连接测试，请回复：连接成功")?;
    Ok(json!({
        "ok": true,
        "model": model.model,
        "base_url": model.base_url,
        "reply": llm::clean_text(&reply),
    }))
}

fn try_content(
    api: &Api,
    config: &LoopConfig,
    state: &mut LoopState,
    dry_run: bool,
    now: i64,
) -> BiliResult<Option<Value>> {
    let actions = content_actions(config);
    if actions.is_empty() {
        return Ok(None);
    }
    let limits = config.effective_limits();
    if !actions
        .iter()
        .any(|action| remaining(&limits, state, action) > 0)
    {
        return Ok(None);
    }
    for _ in 0..5 {
        if let Some(current) = state.current.as_ref() {
            let video_actions = actions_for_video(config, current);
            let has_next = video_actions
                .iter()
                .any(|action| !current.done.contains(action) && remaining(&limits, state, action) > 0);
            if !has_next {
                let bvid = current.bvid.clone();
                mark_seen(state, &bvid);
                state.current = None;
            }
        }
        if state.current.is_none() {
            match pick_video(api, config, state)? {
                Some(video) => state.current = Some(video),
                None => return Ok(None),
            }
        }
        let next = {
            let current = state.current.as_ref().expect("current video");
            actions_for_video(config, current)
                .into_iter()
                .find(|action| !current.done.contains(action) && remaining(&limits, state, action) > 0)
        };
        let Some(action) = next else {
            continue;
        };
        let video = state.current.as_ref().expect("current video").clone();
        if dry_run {
            let detail = plan_detail(config, state, &video, &action);
            if let Some(current) = state.current.as_mut() {
                current.done.push(action.clone());
            }
            bump_counter(state, &action);
            return Ok(Some(json!({
                "executed": true,
                "dry_run": true,
                "action": action,
                "target": video.bvid,
                "title": video.title,
                "detail": detail,
            })));
        }
        let result = execute_content(api, config, state, &video, &action);
        if let Some(current) = state.current.as_mut() {
            if !current.done.contains(&action) {
                current.done.push(action.clone());
            }
        }
        match result {
            Ok(payload) => {
                bump_counter(state, &action);
                record(
                    api,
                    state,
                    &action,
                    true,
                    &video.bvid,
                    &format!("{} · {}", action_label(&action), video.title),
                    now,
                );
                return Ok(Some(json!({
                    "executed": true,
                    "action": action,
                    "target": video.bvid,
                    "title": video.title,
                    "result": payload,
                })));
            }
            Err(err) => return Ok(Some(fail_outcome(api, state, &action, &video.bvid, err, now))),
        }
    }
    Ok(None)
}

fn action_label(action: &str) -> &'static str {
    match action {
        "watch" => "观看",
        "like" => "点赞",
        "fav" => "收藏",
        "coin" => "投币",
        "comment" => "评论",
        _ => "操作",
    }
}

fn try_dm_reply(
    api: &Api,
    config: &LoopConfig,
    state: &mut LoopState,
    dry_run: bool,
    now: i64,
) -> BiliResult<Option<Value>> {
    let auto = &config.dm_auto_reply;
    let use_model = config.model.ready();
    if !use_model && auto.default_reply.is_empty() && auto.rules.is_empty() {
        return Ok(None);
    }
    let sessions = social::dm_sessions(api)?;
    let me = api.mid().unwrap_or(0);
    let items = sessions["items"].as_array().cloned().unwrap_or_default();
    for session in items {
        let talker_id = as_i64(&session["talker_id"]);
        if talker_id <= 0 || talker_id == me {
            continue;
        }
        if as_i64(&session["unread_count"]) <= 0 {
            continue;
        }
        let messages = social::dm_messages(api, talker_id, 20)?;
        let rows = messages["messages"].as_array().cloned().unwrap_or_default();
        let candidate = rows.iter().rev().find(|message| {
            as_i64(&message["sender_uid"]) == talker_id
                && as_i64(&message["msg_type"]) == 1
                && !as_str(&message["content"]).trim().is_empty()
        });
        let Some(message) = candidate else { continue };
        let seq = as_i64(&message["seqno"]).max(as_i64(&message["msg_key"]));
        let key = format!("{talker_id}:{seq}");
        if state.dm_replied.iter().any(|item| item == &key) {
            continue;
        }
        let incoming = as_str(&message["content"]);
        let reply = if use_model {
            match generate_dm_reply(config, talker_id, &incoming) {
                Ok(text) => text,
                Err(err) => {
                    append_log(
                        api,
                        &json!({
                            "at_text": local_datetime(now_unix()),
                            "action": "model",
                            "ok": false,
                            "target": talker_id.to_string(),
                            "message": format!("私信回复生成失败，回退规则：{}", err.message),
                        }),
                    );
                    match match_reply(auto, &incoming) {
                        Some(text) => text,
                        None => continue,
                    }
                }
            }
        } else {
            match match_reply(auto, &incoming) {
                Some(text) => text,
                None => continue,
            }
        };
        if dry_run {
            return Ok(Some(json!({
                "executed": true,
                "dry_run": true,
                "action": "dm_reply",
                "target": talker_id.to_string(),
                "incoming": one_line(&incoming, 80),
                "reply": reply,
            })));
        }
        let payload = social::dm_send(api, talker_id, &reply)?;
        state.dm_replied.push(key);
        truncate_vec(&mut state.dm_replied, 200);
        bump_counter(state, "dm_reply");
        record(
            api,
            state,
            "dm_reply",
            true,
            &talker_id.to_string(),
            &format!("回复私信：{}", one_line(&reply, 60)),
            now,
        );
        return Ok(Some(json!({
            "executed": true,
            "action": "dm_reply",
            "target": talker_id.to_string(),
            "incoming": one_line(&incoming, 80),
            "reply": reply,
            "result": payload,
        })));
    }
    Ok(None)
}

fn try_dynamic(
    api: &Api,
    config: &LoopConfig,
    state: &mut LoopState,
    dry_run: bool,
    now: i64,
) -> BiliResult<Option<Value>> {
    let limits = config.effective_limits();
    if remaining(&limits, state, "dynamic") == 0 {
        return Ok(None);
    }
    let use_model = config.model.ready();
    if !use_model && config.dynamic_templates.is_empty() {
        return Ok(None);
    }
    let date = local_date(now);
    let mut text: Option<String> = None;
    let mut generated_by = "template";
    if use_model {
        match generate_dynamic_text(config, state, &date) {
            Ok(value) => {
                text = Some(value);
                generated_by = "model";
            }
            Err(err) => append_log(
                api,
                &json!({
                    "at_text": local_datetime(now_unix()),
                    "action": "model",
                    "ok": false,
                    "target": "dynamic",
                    "message": format!("动态生成失败，回退模板：{}", err.message),
                }),
            ),
        }
    }
    let mut used_key: Option<String> = None;
    let mut next_index: Option<u32> = None;
    if text.is_none() {
        let len = config.dynamic_templates.len();
        let start = state.template_idx.get("dynamic").copied().unwrap_or(0) as usize;
        for offset in 0..len {
            let index = (start + offset) % len;
            let key = format!("dynamic:{date}:{index}");
            if state.sent_keys.iter().any(|item| item == &key) {
                continue;
            }
            text = Some(render_simple(&config.dynamic_templates[index], &date));
            used_key = Some(key);
            next_index = Some(((index + 1) % len) as u32);
            break;
        }
    }
    let Some(text) = text else {
        return Ok(None);
    };
    if dry_run {
        return Ok(Some(json!({
            "executed": true,
            "dry_run": true,
            "action": "dynamic",
            "target": "dynamic",
            "content": text,
            "generated_by": generated_by,
        })));
    }
    let payload = social::dynamic_post(api, &text, &[])?;
    if let Some(key) = used_key {
        state.sent_keys.push(key);
        truncate_vec(&mut state.sent_keys, 200);
    }
    if let Some(index) = next_index {
        state.template_idx.insert("dynamic".to_string(), index);
    }
    bump_counter(state, "dynamic");
    record(
        api,
        state,
        "dynamic",
        true,
        "dynamic",
        &format!("发布动态：{}", one_line(&text, 60)),
        now,
    );
    Ok(Some(json!({
        "executed": true,
        "action": "dynamic",
        "target": "dynamic",
        "dynamic_id": payload["dynamic_id"].clone(),
        "content": text,
        "generated_by": generated_by,
        "result": payload,
    })))
}

fn try_dm_send(
    api: &Api,
    config: &LoopConfig,
    state: &mut LoopState,
    dry_run: bool,
    now: i64,
) -> BiliResult<Option<Value>> {
    let limits = config.effective_limits();
    if remaining(&limits, state, "dm") == 0 {
        return Ok(None);
    }
    let date = local_date(now);
    for target in &config.dm_targets {
        if target.mid <= 0 || target.text.trim().is_empty() {
            continue;
        }
        let key = format!("dm:{date}:{}", target.mid);
        if state.sent_keys.iter().any(|item| item == &key) {
            continue;
        }
        let text = render_simple(&target.text, &date);
        if dry_run {
            return Ok(Some(json!({
                "executed": true,
                "dry_run": true,
                "action": "dm_send",
                "target": target.mid.to_string(),
                "content": text,
            })));
        }
        let payload = social::dm_send(api, target.mid, &text)?;
        state.sent_keys.push(key);
        truncate_vec(&mut state.sent_keys, 200);
        bump_counter(state, "dm");
        record(
            api,
            state,
            "dm_send",
            true,
            &target.mid.to_string(),
            &format!("发送私信：{}", one_line(&text, 60)),
            now,
        );
        return Ok(Some(json!({
            "executed": true,
            "action": "dm_send",
            "target": target.mid.to_string(),
            "content": text,
            "result": payload,
        })));
    }
    Ok(None)
}

fn try_upload(
    api: &Api,
    config: &LoopConfig,
    state: &mut LoopState,
    dry_run: bool,
    now: i64,
) -> BiliResult<Option<Value>> {
    let limits = config.effective_limits();
    if remaining(&limits, state, "upload") == 0 {
        return Ok(None);
    }
    for stage_id in &config.pending_stages {
        if state.uploaded_stages.iter().any(|item| item == stage_id) {
            continue;
        }
        if dry_run {
            return Ok(Some(json!({
                "executed": true,
                "dry_run": true,
                "action": "upload",
                "target": stage_id,
            })));
        }
        let payload = upload::commit(api, stage_id, true, None)?;
        state.uploaded_stages.push(stage_id.clone());
        truncate_vec(&mut state.uploaded_stages, 50);
        bump_counter(state, "upload");
        record(
            api,
            state,
            "upload",
            true,
            stage_id,
            &format!("发布视频：{}", as_str(&payload["bvid"])),
            now,
        );
        return Ok(Some(json!({
            "executed": true,
            "action": "upload",
            "target": stage_id,
            "result": payload,
        })));
    }
    Ok(None)
}

fn tick(
    api: &Api,
    config: &LoopConfig,
    state: &mut LoopState,
    dry_run: bool,
    now: i64,
) -> BiliResult<Value> {
    if !config.schedule.contains(now) {
        return Ok(json!({
            "executed": false,
            "reason": "off_hours",
            "next_open": config.schedule.next_open(now),
            "schedule": config.schedule.label(),
        }));
    }
    if config.min_interval_seconds > 0
        && state.last_action_at > 0
        && now - state.last_action_at < config.min_interval_seconds
    {
        return Ok(json!({
            "executed": false,
            "reason": "cooldown",
            "retry_after": config.min_interval_seconds - (now - state.last_action_at),
        }));
    }
    let limits = config.effective_limits();
    let has_quota = |limits: &BTreeMap<String, u32>, state: &LoopState, action: &str| {
        remaining(limits, state, action) > 0
    };

    if config.dm_auto_reply.enabled && has_quota(&limits, state, "dm_reply") {
        match try_dm_reply(api, config, state, dry_run, now) {
            Ok(Some(outcome)) => return Ok(outcome),
            Ok(None) => {}
            Err(err) => return Ok(fail_outcome(api, state, "dm_reply", "", err, now)),
        }
    }
    if let Some(outcome) = try_content(api, config, state, dry_run, now)? {
        return Ok(outcome);
    }
    if !config.dynamic_templates.is_empty() && has_quota(&limits, state, "dynamic") {
        match try_dynamic(api, config, state, dry_run, now) {
            Ok(Some(outcome)) => return Ok(outcome),
            Ok(None) => {}
            Err(err) => return Ok(fail_outcome(api, state, "dynamic", "", err, now)),
        }
    }
    if !config.dm_targets.is_empty() && has_quota(&limits, state, "dm") {
        match try_dm_send(api, config, state, dry_run, now) {
            Ok(Some(outcome)) => return Ok(outcome),
            Ok(None) => {}
            Err(err) => return Ok(fail_outcome(api, state, "dm_send", "", err, now)),
        }
    }
    if !config.pending_stages.is_empty() && has_quota(&limits, state, "upload") {
        match try_upload(api, config, state, dry_run, now) {
            Ok(Some(outcome)) => return Ok(outcome),
            Ok(None) => {}
            Err(err) => return Ok(fail_outcome(api, state, "upload", "", err, now)),
        }
    }
    Ok(json!({ "executed": false, "reason": "idle" }))
}

/// Run one planned step and persist state.
pub fn step(api: &Api, confirm: bool, dry_run: bool) -> BiliResult<Value> {
    if !confirm && !dry_run {
        return Err(BiliError::usage(
            "自循环写操作需要 --confirm（请先在页面上确认）",
        ));
    }
    let config = load_config(api);
    let mut state = load_state(api);
    let now = now_unix();
    rollover(&mut state, now);
    let outcome = tick(api, &config, &mut state, dry_run, now)?;
    if !dry_run {
        save_state(api, &state)?;
    }
    Ok(outcome)
}

/// Run bounded ticks: `cycles == 0` runs until `max_seconds` or idle.
pub fn run(
    api: &Api,
    cycles: u32,
    interval: i64,
    confirm: bool,
    dry_run: bool,
    max_seconds: i64,
) -> BiliResult<Value> {
    if !confirm && !dry_run {
        return Err(BiliError::usage(
            "自循环写操作需要 --confirm（请先在页面上确认）",
        ));
    }
    let config = load_config(api);
    let mut state = load_state(api);
    let started = now_unix();
    let deadline = started + max_seconds.clamp(5, 570);
    let interval = interval.clamp(0, 120);
    let mut executed = 0u32;
    let mut ticks = 0u32;
    let mut outcomes: Vec<Value> = Vec::new();
    let mut stopped_reason = String::new();
    let mut next_open = String::new();
    loop {
        if cycles > 0 && ticks >= cycles {
            break;
        }
        if now_unix() >= deadline {
            stopped_reason = "max_seconds".to_string();
            break;
        }
        let now = now_unix();
        rollover(&mut state, now);
        let outcome = match tick(api, &config, &mut state, dry_run, now) {
            Ok(value) => value,
            Err(err) => {
                let failure = fail_outcome(api, &mut state, "tick", "", err, now);
                if !dry_run {
                    let _ = save_state(api, &state);
                }
                outcomes.push(failure);
                stopped_reason = "error".to_string();
                break;
            }
        };
        ticks += 1;
        let reason = as_str(&outcome["reason"]);
        let is_executed = outcome["executed"].as_bool().unwrap_or(false);
        let is_stopped = outcome["stopped"].as_bool().unwrap_or(false);
        if is_executed {
            executed += 1;
        }
        if reason != "cooldown" {
            outcomes.push(outcome.clone());
        }
        if !dry_run {
            save_state(api, &state)?;
        }
        if is_stopped {
            stopped_reason = as_str(&outcome["stopped_reason"]);
            if stopped_reason.is_empty() {
                stopped_reason = "stopped".to_string();
            }
            break;
        }
        if reason == "idle" {
            break;
        }
        if reason == "off_hours" {
            stopped_reason = "off_hours".to_string();
            next_open = as_str(&outcome["next_open"]);
            break;
        }
        if reason == "cooldown" {
            let wait = as_i64(&outcome["retry_after"]).clamp(1, 30);
            if now_unix() + wait >= deadline {
                stopped_reason = "max_seconds".to_string();
                break;
            }
            std::thread::sleep(Duration::from_secs(wait as u64));
            continue;
        }
        if cycles > 0 && ticks >= cycles {
            break;
        }
        if interval > 0 {
            let wait = interval + (now_unix() % 3);
            if now_unix() + wait >= deadline {
                stopped_reason = "max_seconds".to_string();
                break;
            }
            std::thread::sleep(Duration::from_secs(wait as u64));
        }
    }
    if !dry_run {
        save_state(api, &state)?;
    }
    Ok(json!({
        "executed": executed,
        "ticks": ticks,
        "dry_run": dry_run,
        "stopped_reason": stopped_reason,
        "next_open": next_open,
        "outcomes": outcomes,
        "date": local_date(now_unix()),
        "counters": state.counters,
        "elapsed_seconds": now_unix() - started,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config_with(patch: Value) -> LoopConfig {
        let mut current = serde_json::to_value(LoopConfig::default()).unwrap();
        if let (Some(target), Some(patch)) = (current.as_object_mut(), patch.as_object()) {
            for (key, value) in patch {
                target.insert(key.clone(), value.clone());
            }
        }
        let mut config: LoopConfig = serde_json::from_value(current).unwrap();
        config.normalize();
        config
    }

    #[test]
    fn defaults_are_normalized() {
        let mut config = LoopConfig::default();
        config.normalize();
        assert_eq!(config.actions, vec!["watch", "like", "fav", "coin", "comment"]);
        assert_eq!(config.feed_source, "rcmd");
        assert_eq!(config.watch_seconds, 30);
        assert_eq!(config.min_interval_seconds, 8);
        assert_eq!(config.coin_count, 1);
        assert_eq!(config.effective_limits()["like"], 20);
        assert_eq!(config.effective_limits()["upload"], 1);
        assert!(!config.enabled);
    }

    #[test]
    fn enabled_flag_is_configurable() {
        assert!(CONFIG_KEYS.contains(&"enabled"));
        let config = config_with(json!({"enabled": true}));
        assert!(config.enabled);
        let config = config_with(json!({"enabled": false}));
        assert!(!config.enabled);
    }

    #[test]
    fn limits_are_clamped_and_unknown_keys_dropped() {
        let config = config_with(json!({
            "daily_limits": {"like": 999, "comment": 2, "bogus": 5},
            "watch_seconds": 9999,
            "min_interval_seconds": -5,
            "coin_count": 9,
            "actions": ["like", "like", "bogus", "watch"]
        }));
        let limits = config.effective_limits();
        assert_eq!(limits["like"], 100);
        assert_eq!(limits["comment"], 2);
        assert!(!limits.contains_key("bogus"));
        assert_eq!(config.watch_seconds, 600);
        assert_eq!(config.min_interval_seconds, 0);
        assert_eq!(config.coin_count, 2);
        assert_eq!(config.actions, vec!["like", "watch"]);
    }

    #[test]
    fn search_source_requires_keywords() {
        let config = config_with(json!({"feed_source": "search"}));
        assert_eq!(config.feed_source, "rcmd");
        let config = config_with(json!({"feed_source": "search", "keywords": ["rust"]}));
        assert_eq!(config.feed_source, "search");
    }

    #[test]
    fn rollover_resets_daily_fields_but_keeps_seen() {
        let mut state = LoopState {
            date: "2026-12-23".to_string(),
            counters: BTreeMap::from([("like".to_string(), 5)]),
            seen: vec!["BV1".to_string()],
            sent_keys: vec!["dynamic:2026-12-23:0".to_string()],
            dm_replied: vec!["1:2".to_string()],
            stopped_reason: "风控".to_string(),
            risk_streak: 1,
            ..Default::default()
        };
        // 2026-11-24T00:00:00Z → 2026-11-24 in UTC+8.
        rollover(&mut state, 1_795_478_400);
        assert_eq!(state.date, "2026-11-24");
        assert!(state.counters.is_empty());
        assert!(state.sent_keys.is_empty());
        assert!(state.dm_replied.is_empty());
        assert!(state.stopped_reason.is_empty());
        assert_eq!(state.risk_streak, 0);
        assert_eq!(state.seen, vec!["BV1".to_string()]);
    }

    #[test]
    fn matches_dm_reply_rules_then_default() {
        let auto = DmAutoReply {
            enabled: true,
            default_reply: "收到".to_string(),
            rules: vec![DmRule {
                keyword: "你好".to_string(),
                reply: "你好呀".to_string(),
            }],
        };
        assert_eq!(match_reply(&auto, "你好，在吗").as_deref(), Some("你好呀"));
        assert_eq!(match_reply(&auto, "随便聊聊").as_deref(), Some("收到"));
        let empty = DmAutoReply::default();
        assert_eq!(match_reply(&empty, "你好"), None);
    }

    #[test]
    fn renders_templates_and_rotates() {
        let video = CurrentVideo {
            bvid: "BV1xx411c7mD".to_string(),
            title: "标题".to_string(),
            author: "UP".to_string(),
            ..Default::default()
        };
        assert_eq!(
            render_template("看了 {author} 的 {title} {bvid}", &video),
            "看了 UP 的 标题 BV1xx411c7mD"
        );
        assert_eq!(render_simple("今天 {date}", "2026-12-24"), "今天 2026-12-24");

        let mut state = LoopState::default();
        let templates = vec!["a".to_string(), "b".to_string()];
        assert_eq!(pick_template(&templates, &mut state, "comment").as_deref(), Some("a"));
        assert_eq!(pick_template(&templates, &mut state, "comment").as_deref(), Some("b"));
        assert_eq!(pick_template(&templates, &mut state, "comment").as_deref(), Some("a"));
        assert_eq!(pick_template(&[], &mut state, "comment"), None);
    }

    #[test]
    fn comment_action_requires_template() {
        let config = config_with(json!({"actions": ["watch", "comment"]}));
        assert_eq!(content_actions(&config), vec!["watch"]);
        let config = config_with(json!({
            "actions": ["watch", "comment"],
            "comment_templates": ["不错"]
        }));
        assert_eq!(content_actions(&config), vec!["watch", "comment"]);
    }

    #[test]
    fn normalizes_targets_and_stages() {
        let config = config_with(json!({
            "dm_targets": [
                {"mid": 0, "text": "x"},
                {"mid": 42, "text": "  hi  "},
                {"mid": 42, "text": "dup"}
            ],
            "pending_stages": [" s1 ", "s1", ""]
        }));
        assert_eq!(config.dm_targets.len(), 1);
        assert_eq!(config.dm_targets[0].mid, 42);
        assert_eq!(config.dm_targets[0].text, "hi");
        assert_eq!(config.pending_stages, vec!["s1"]);
    }

    #[test]
    fn state_round_trips() {
        let state = LoopState {
            date: "2026-12-24".to_string(),
            counters: BTreeMap::from([("watch".to_string(), 2)]),
            current: Some(CurrentVideo {
                bvid: "BV1".to_string(),
                done: vec!["watch".to_string()],
                ..Default::default()
            }),
            ..Default::default()
        };
        let text = serde_json::to_string(&state).unwrap();
        let parsed: LoopState = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed.counters["watch"], 2);
        assert_eq!(parsed.current.unwrap().bvid, "BV1");
    }

    #[test]
    fn schedule_windows_weekdays_and_overnight() {
        let mut schedule = WorkSchedule {
            enabled: true,
            weekdays: vec![1, 2, 3, 4, 5],
            windows: vec![
                TimeWindow {
                    start: "9:00".to_string(),
                    end: "12:00".to_string(),
                },
                TimeWindow {
                    start: "14:00".to_string(),
                    end: "18:30".to_string(),
                },
                TimeWindow {
                    start: "bad".to_string(),
                    end: "10:00".to_string(),
                },
                TimeWindow {
                    start: "10:00".to_string(),
                    end: "10:00".to_string(),
                },
            ],
        };
        schedule.normalize();
        assert_eq!(schedule.windows.len(), 2);
        assert_eq!(schedule.windows[0].start, "09:00");
        // 2026-11-24T00:00:00Z = Tuesday 08:00 UTC+8.
        let tuesday_8 = 1_795_478_400;
        assert!(!schedule.contains(tuesday_8));
        assert!(schedule.contains(tuesday_8 + 3600)); // 09:00
        assert!(!schedule.contains(tuesday_8 + 5 * 3600)); // 13:00
        assert!(schedule.contains(tuesday_8 + 7 * 3600)); // 15:00
        // Saturday 08:00 is outside the weekday filter; next open is Monday 09:00.
        let saturday_8 = tuesday_8 + 4 * 86_400;
        assert!(!schedule.contains(saturday_8));
        let next = schedule.next_open(saturday_8).unwrap();
        assert!(next.starts_with("2026-11-30 09:00"), "next={next}");

        let mut overnight = WorkSchedule {
            enabled: true,
            weekdays: vec![],
            windows: vec![TimeWindow {
                start: "22:00".to_string(),
                end: "02:00".to_string(),
            }],
        };
        overnight.normalize();
        assert!(overnight.contains(tuesday_8 + 15 * 3600)); // 23:00
        assert!(overnight.contains(tuesday_8 + 17 * 3600)); // next day 01:00
        assert!(!overnight.contains(tuesday_8 + 4 * 3600)); // 12:00
    }

    #[test]
    fn schedule_disabled_is_always_active() {
        let schedule = WorkSchedule::default();
        assert!(schedule.contains(1_795_478_400));
        assert_eq!(schedule.next_open(1_795_478_400), None);
        assert_eq!(schedule.label(), "全天");
    }

    #[test]
    fn parses_video_decision_with_fences_and_clamps() {
        let config = config_with(json!({"watch_seconds": 60}));
        let reply = "```json\n{\"watch_seconds\": 999, \"like\": true, \"fav\": false, \"coin\": 5, \"comment\": \"  好内容  \"}\n```";
        let (plan, watch, coin, comment) = parse_video_decision(reply, &config).unwrap();
        assert_eq!(watch, 60);
        assert_eq!(coin, 2);
        assert_eq!(comment, "好内容");
        assert_eq!(plan, vec!["watch", "like", "coin", "comment"]);

        let skip = parse_video_decision("{\"watch_seconds\": 0, \"like\": false}", &config).unwrap();
        assert!(skip.0.is_empty());
        assert_eq!(skip.1, 0);
        assert!(parse_video_decision("not json", &config).is_none());
    }

    #[test]
    fn ai_plan_filters_configured_actions() {
        let config = config_with(json!({"actions": ["watch", "like", "comment"]}));
        let mut video = CurrentVideo {
            ai_planned: true,
            ai_plan: vec!["like".to_string(), "fav".to_string()],
            ..Default::default()
        };
        assert_eq!(actions_for_video(&config, &video), vec!["like"]);
        video.ai_planned = false;
        assert_eq!(actions_for_video(&config, &video), vec!["watch", "like"]);
    }
}
