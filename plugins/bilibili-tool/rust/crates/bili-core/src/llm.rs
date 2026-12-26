//! OpenAI-compatible chat completions client used by the autonomous loop.
//!
//! The model is fully user-configurable (`base_url` / `model` / `api_key` /
//! `persona`). API keys may also come from `HAPPYCLAW_BILI_LLM_API_KEY`,
//! `OPENAI_API_KEY` or `DEEPSEEK_API_KEY` when the config field is blank.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::error::{BiliError, BiliResult};
use crate::util::as_str;

const CODE_MODEL: &str = "BILI_MODEL_ERROR";

fn default_temperature() -> f32 {
    0.8
}

fn default_max_tokens() -> u32 {
    400
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default = "default_temperature")]
    pub temperature: f32,
    #[serde(default = "default_max_tokens")]
    pub max_tokens: u32,
    #[serde(default)]
    pub persona: String,
}

impl Default for ModelConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            base_url: String::new(),
            model: String::new(),
            api_key: String::new(),
            temperature: default_temperature(),
            max_tokens: default_max_tokens(),
            persona: String::new(),
        }
    }
}

fn env_or(name: &str, fallback: &str) -> String {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| fallback.to_string())
}

impl ModelConfig {
    pub fn normalize(&mut self) {
        self.base_url = self.base_url.trim().trim_end_matches('/').to_string();
        if self.base_url.is_empty() {
            self.base_url = env_or("HAPPYCLAW_BILI_LLM_BASE_URL", "https://api.openai.com/v1");
        }
        self.model = self.model.trim().to_string();
        if self.model.is_empty() {
            self.model = env_or("HAPPYCLAW_BILI_LLM_MODEL", "gpt-4o-mini");
        }
        self.api_key = self.api_key.trim().to_string();
        self.temperature = ((self.temperature.clamp(0.0, 2.0) * 100.0).round()) / 100.0;
        self.max_tokens = self.max_tokens.clamp(32, 2000);
        self.persona = self.persona.trim().chars().take(1000).collect();
    }

    pub fn resolved_api_key(&self) -> String {
        if !self.api_key.trim().is_empty() {
            return self.api_key.trim().to_string();
        }
        for name in [
            "HAPPYCLAW_BILI_LLM_API_KEY",
            "OPENAI_API_KEY",
            "DEEPSEEK_API_KEY",
        ] {
            if let Ok(value) = std::env::var(name) {
                if !value.trim().is_empty() {
                    return value.trim().to_string();
                }
            }
        }
        String::new()
    }

    fn is_local(&self) -> bool {
        self.base_url.contains("localhost") || self.base_url.contains("127.0.0.1")
    }

    /// Enabled and has everything needed to call the endpoint.
    pub fn ready(&self) -> bool {
        self.enabled
            && !self.base_url.is_empty()
            && !self.model.is_empty()
            && (self.is_local() || !self.resolved_api_key().is_empty())
    }
}

/// Send a chat completion request and return the assistant message text.
pub fn chat(config: &ModelConfig, system: &str, user: &str) -> BiliResult<String> {
    if !config.ready() {
        return Err(BiliError::new(
            CODE_MODEL,
            "工作模型未就绪：请在自循环页启用并填写 base_url / model / api_key（或设置 HAPPYCLAW_BILI_LLM_API_KEY）",
            "model",
            2,
            false,
        ));
    }
    let url = format!("{}/chat/completions", config.base_url.trim_end_matches('/'));
    let body = json!({
        "model": config.model,
        "messages": [
            { "role": "system", "content": system },
            { "role": "user", "content": user }
        ],
        "temperature": config.temperature,
        "max_tokens": config.max_tokens,
        "stream": false
    });
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(60))
        .build();
    let mut request = agent.post(&url).set("Content-Type", "application/json");
    let key = config.resolved_api_key();
    if !key.is_empty() {
        request = request.set("Authorization", &format!("Bearer {key}"));
    }
    let response = request.send_string(&body.to_string()).map_err(|err| match err {
        ureq::Error::Status(code, resp) => {
            let detail = resp.into_string().unwrap_or_default();
            let detail = detail.chars().take(200).collect::<String>();
            BiliError::new(
                CODE_MODEL,
                format!("模型接口返回 HTTP {code}：{detail}"),
                "model",
                10,
                code >= 500,
            )
        }
        ureq::Error::Transport(transport) => BiliError::new(
            CODE_MODEL,
            format!("模型接口网络错误：{transport}"),
            "model",
            10,
            true,
        ),
    })?;
    let payload: Value = response.into_json().map_err(|err| {
        BiliError::new(
            CODE_MODEL,
            format!("模型接口返回非 JSON：{err}"),
            "model",
            10,
            true,
        )
    })?;
    let content = payload
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if content.is_empty() {
        return Err(BiliError::new(
            CODE_MODEL,
            "模型接口没有返回内容",
            "model",
            10,
            true,
        ));
    }
    Ok(content.to_string())
}

/// Pull the first JSON object out of a model reply (tolerates ``` fences and
/// leading/trailing prose).
pub fn extract_json_object(text: &str) -> Option<Value> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    if end <= start {
        return None;
    }
    serde_json::from_str::<Value>(&text[start..=end]).ok()
}

/// Plain text reply cleanup: drop surrounding fences and quotes.
pub fn clean_text(text: &str) -> String {
    let trimmed = text.trim();
    let without_fence = if trimmed.starts_with("```") {
        let inner = trimmed
            .trim_start_matches("```")
            .trim_start_matches(|c: char| c.is_ascii_alphanumeric());
        inner.trim().trim_end_matches("```").trim()
    } else {
        trimmed
    };
    without_fence
        .trim_matches(|c| c == '"' || c == '\'' || c == '“' || c == '”')
        .trim()
        .to_string()
}

/// Best-effort title from a JSON string field, used for concise summaries.
pub fn json_text(value: &Value, pointer: &str) -> String {
    as_str(&value[pointer]).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_defaults_and_clamps() {
        let mut config = ModelConfig {
            enabled: true,
            base_url: " https://api.example.com/v1/ ".to_string(),
            model: "  ".to_string(),
            temperature: 9.0,
            max_tokens: 5,
            persona: "  人设  ".to_string(),
            ..Default::default()
        };
        config.normalize();
        assert_eq!(config.base_url, "https://api.example.com/v1");
        assert!(!config.model.is_empty());
        assert_eq!(config.temperature, 2.0);
        assert_eq!(config.max_tokens, 32);
        assert_eq!(config.persona, "人设");
    }

    #[test]
    fn ready_requires_key_unless_local() {
        let mut config = ModelConfig {
            enabled: true,
            base_url: "https://api.example.com/v1".to_string(),
            model: "m".to_string(),
            api_key: String::new(),
            ..Default::default()
        };
        config.normalize();
        // Env vars in the test runner are not guaranteed, so only assert local bypass.
        config.base_url = "http://127.0.0.1:11434/v1".to_string();
        assert!(config.ready());
        config.enabled = false;
        assert!(!config.ready());
    }

    #[test]
    fn extracts_json_from_fenced_reply() {
        let reply = "好的：\n```json\n{\"like\": true, \"comment\": \"不错\"}\n```\n";
        let value = extract_json_object(reply).unwrap();
        assert_eq!(value["like"], true);
        assert_eq!(value["comment"], "不错");
        assert!(extract_json_object("no json here").is_none());
    }

    #[test]
    fn cleans_text_reply() {
        assert_eq!(clean_text("  \"你好呀\"  "), "你好呀");
        assert_eq!(clean_text("```\n正文\n```"), "正文");
    }
}
