//! HTTP client: shared headers, cookie injection and upstream error mapping.

use std::io::Read;
use std::time::Duration;

use serde_json::Value;

use crate::error::{BiliError, BiliResult, CODE_NOT_FOUND, CODE_NOT_LOGGED_IN, CODE_RISK};
use crate::store::Credentials;

pub const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
(KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";

pub const REFERER: &str = "https://www.bilibili.com/";

pub struct Client {
    agent: ureq::Agent,
    cookie: String,
    pub csrf: String,
}

impl Client {
    pub fn new(creds: &Credentials) -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .user_agent(UA)
            .build();
        Self {
            agent,
            cookie: creds.cookie_header(),
            csrf: creds.bili_jct.clone(),
        }
    }

    pub fn cookie(&self) -> &str {
        &self.cookie
    }

    pub fn require_login(&self, phase: &'static str) -> BiliResult<()> {
        if self.cookie.is_empty() {
            return Err(BiliError::not_logged_in(phase));
        }
        Ok(())
    }

    pub fn require_csrf(&self, phase: &'static str) -> BiliResult<()> {
        self.require_login(phase)?;
        if self.csrf.is_empty() {
            return Err(BiliError::not_logged_in(phase));
        }
        Ok(())
    }

    // ureq's error type is large; boxing it here would only complicate every caller.
    #[allow(clippy::result_large_err)]
    fn decorate<F>(
        &self,
        request: ureq::Request,
        extra: &[(&str, &str)],
        build: F,
    ) -> Result<ureq::Response, ureq::Error>
    where
        F: FnOnce(ureq::Request) -> Result<ureq::Response, ureq::Error>,
    {
        let mut request = request
            .set("Referer", REFERER)
            .set("Origin", "https://www.bilibili.com");
        if !self.cookie.is_empty() {
            request = request.set("Cookie", &self.cookie);
        }
        for (key, value) in extra {
            request = request.set(key, value);
        }
        build(request)
    }

    fn send<F>(&self, phase: &'static str, url: &str, build: F) -> BiliResult<Vec<u8>>
    where
        F: FnOnce(ureq::Request) -> Result<ureq::Response, ureq::Error>,
    {
        let request = self.decorate(self.agent.get(url), &[], build);
        match request {
            Ok(resp) => read_body(resp, phase),
            Err(ureq::Error::Status(code, resp)) => {
                let detail = resp.into_string().unwrap_or_default();
                Err(map_status(code, &detail, phase))
            }
            Err(ureq::Error::Transport(err)) => Err(BiliError::network(err.to_string(), phase)),
        }
    }

    pub fn get_bytes(&self, url: &str, phase: &'static str) -> BiliResult<Vec<u8>> {
        let mut last_error = None;
        for attempt in 0..2 {
            match self.send(phase, url, |req| req.call()) {
                Ok(body) => return Ok(body),
                Err(err) if err.retryable && attempt == 0 => {
                    std::thread::sleep(Duration::from_millis(500));
                    last_error = Some(err);
                }
                Err(err) => return Err(err),
            }
        }
        Err(last_error.unwrap_or_else(|| BiliError::network("请求失败", phase)))
    }

    pub fn get_text(&self, url: &str, phase: &'static str) -> BiliResult<String> {
        let bytes = self.get_bytes(url, phase)?;
        Ok(String::from_utf8_lossy(&bytes).to_string())
    }

    pub fn get_json(&self, url: &str, phase: &'static str) -> BiliResult<Value> {
        let text = self.get_text(url, phase)?;
        let value: Value = serde_json::from_str(&text).map_err(|err| {
            BiliError::risk(
                format!("上游返回了非 JSON 响应（{err}），可能触发了风控"),
                phase,
            )
        })?;
        check_api_code(&value, phase)?;
        Ok(value)
    }

    pub fn post_form(
        &self,
        url: &str,
        form: &[(&str, String)],
        phase: &'static str,
    ) -> BiliResult<Value> {
        self.post_form_with(url, form, None, phase)
    }

    /// Like [`post_form`], but overrides `Referer`/`Origin` for legacy `vc` hosts
    /// that reject requests originating from `www.bilibili.com`.
    pub fn post_form_with_referer(
        &self,
        url: &str,
        form: &[(&str, String)],
        referer: &str,
        phase: &'static str,
    ) -> BiliResult<Value> {
        self.post_form_with(url, form, Some(referer), phase)
    }

    fn post_form_with(
        &self,
        url: &str,
        form: &[(&str, String)],
        referer: Option<&str>,
        phase: &'static str,
    ) -> BiliResult<Value> {
        let body = form
            .iter()
            .map(|(key, value)| format!("{}={}", key, crate::util::url_encode(value)))
            .collect::<Vec<_>>()
            .join("&");
        let origin = referer.map(origin_of);
        let mut extra: Vec<(&str, &str)> = vec![("Content-Type", "application/x-www-form-urlencoded")];
        if let Some(value) = referer {
            extra.push(("Referer", value));
        }
        if let Some(value) = origin.as_deref() {
            extra.push(("Origin", value));
        }
        let result = self.decorate(self.agent.post(url), &extra, |req| req.send_string(&body));
        let text = match result {
            Ok(resp) => resp.into_string().unwrap_or_default(),
            Err(ureq::Error::Status(code, resp)) => {
                let detail = resp.into_string().unwrap_or_default();
                return Err(map_status(code, &detail, phase));
            }
            Err(ureq::Error::Transport(err)) => {
                return Err(BiliError::network(err.to_string(), phase));
            }
        };
        let value: Value = serde_json::from_str(&text)
            .map_err(|err| BiliError::risk(format!("表单提交返回非 JSON（{err}）"), phase))?;
        check_api_code(&value, phase)?;
        Ok(value)
    }

    pub fn post_json(&self, url: &str, body: &Value, phase: &'static str) -> BiliResult<Value> {
        let extra = [("Content-Type", "application/json")];
        let payload = body.to_string();
        let result = self.decorate(self.agent.post(url), &extra, |req| {
            req.send_string(&payload)
        });
        let text = match result {
            Ok(resp) => resp.into_string().unwrap_or_default(),
            Err(ureq::Error::Status(code, resp)) => {
                let detail = resp.into_string().unwrap_or_default();
                return Err(map_status(code, &detail, phase));
            }
            Err(ureq::Error::Transport(err)) => {
                return Err(BiliError::network(err.to_string(), phase));
            }
        };
        let value: Value = serde_json::from_str(&text)
            .map_err(|err| BiliError::risk(format!("JSON 提交返回非 JSON（{err}）"), phase))?;
        check_api_code(&value, phase)?;
        Ok(value)
    }

    /// PUT raw bytes (UPOS chunk upload); returns the response body as JSON when possible.
    pub fn put_bytes(
        &self,
        url: &str,
        bytes: &[u8],
        headers: &[(&str, &str)],
        phase: &'static str,
    ) -> BiliResult<Value> {
        let result = self.decorate(self.agent.put(url), headers, |req| req.send_bytes(bytes));
        let text = match result {
            Ok(resp) => resp.into_string().unwrap_or_default(),
            Err(ureq::Error::Status(code, resp)) => {
                let detail = resp.into_string().unwrap_or_default();
                return Err(map_status(code, &detail, phase));
            }
            Err(ureq::Error::Transport(err)) => {
                return Err(BiliError::network(err.to_string(), phase));
            }
        };
        if text.trim().is_empty() {
            return Ok(Value::Null);
        }
        Ok(serde_json::from_str(&text).unwrap_or(Value::String(text)))
    }

    /// POST a pre-built body (multipart cover uploads).
    pub fn post_bytes(
        &self,
        url: &str,
        body: &[u8],
        content_type: &str,
        phase: &'static str,
    ) -> BiliResult<Value> {
        let extra = [("Content-Type", content_type)];
        let result = self.decorate(self.agent.post(url), &extra, |req| req.send_bytes(body));
        let text = match result {
            Ok(resp) => resp.into_string().unwrap_or_default(),
            Err(ureq::Error::Status(code, resp)) => {
                let detail = resp.into_string().unwrap_or_default();
                return Err(map_status(code, &detail, phase));
            }
            Err(ureq::Error::Transport(err)) => {
                return Err(BiliError::network(err.to_string(), phase));
            }
        };
        let value: Value = serde_json::from_str(&text)
            .map_err(|err| BiliError::risk(format!("上传返回非 JSON（{err}）"), phase))?;
        check_api_code(&value, phase)?;
        Ok(value)
    }

    pub fn post_empty(&self, url: &str, phase: &'static str) -> BiliResult<Value> {
        let result = self.decorate(self.agent.post(url), &[], |req| req.call());
        let text = match result {
            Ok(resp) => resp.into_string().unwrap_or_default(),
            Err(ureq::Error::Status(code, resp)) => {
                let detail = resp.into_string().unwrap_or_default();
                return Err(map_status(code, &detail, phase));
            }
            Err(ureq::Error::Transport(err)) => {
                return Err(BiliError::network(err.to_string(), phase));
            }
        };
        if text.trim().is_empty() {
            return Ok(Value::Null);
        }
        Ok(serde_json::from_str(&text).unwrap_or(Value::String(text)))
    }
}

/// `https://t.bilibili.com/` → `https://t.bilibili.com`.
fn origin_of(referer: &str) -> String {
    match referer.split_once("://") {
        Some((scheme, rest)) => {
            let host = rest.split('/').next().unwrap_or(rest);
            format!("{scheme}://{host}")
        }
        None => referer.trim_end_matches('/').to_string(),
    }
}

fn read_body(resp: ureq::Response, phase: &'static str) -> BiliResult<Vec<u8>> {
    let mut bytes = Vec::new();
    resp.into_reader()
        .read_to_end(&mut bytes)
        .map_err(|err| BiliError::network(err.to_string(), phase))?;
    Ok(bytes)
}

fn map_status(code: u16, detail: &str, phase: &'static str) -> BiliError {
    let snippet = detail.chars().take(200).collect::<String>();
    if code == 401 || code == 403 {
        return BiliError::new(
            CODE_RISK,
            format!("HTTP {code}: {snippet}"),
            phase,
            4,
            false,
        );
    }
    if code == 404 {
        return BiliError::new(
            CODE_NOT_FOUND,
            format!("HTTP 404: {snippet}"),
            phase,
            5,
            false,
        );
    }
    BiliError::new(
        CODE_RISK,
        format!("HTTP {code}: {snippet}"),
        phase,
        4,
        code >= 500,
    )
}

/// Normalize Bilibili's `{"code": 0, "message": ...}` envelope.
pub fn check_api_code(value: &Value, phase: &'static str) -> BiliResult<()> {
    let code = value.get("code").and_then(Value::as_i64).unwrap_or(0);
    if code == 0 {
        return Ok(());
    }
    let message = value
        .get("message")
        .map(crate::util::as_str)
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| format!("上游返回 code={code}"));
    match code {
        -101 | -400 => Err(BiliError::new(CODE_NOT_LOGGED_IN, message, phase, 3, false)),
        -404 | 62002 | 62004 | 62012 => {
            Err(BiliError::new(CODE_NOT_FOUND, message, phase, 5, false))
        }
        _ => Err(BiliError::risk(message, phase)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn maps_upstream_codes() {
        assert!(check_api_code(&json!({"code": 0}), "test").is_ok());
        let not_logged_in =
            check_api_code(&json!({"code": -101, "message": "账号未登录"}), "test").unwrap_err();
        assert_eq!(not_logged_in.exit_code, 3);
        let missing = check_api_code(&json!({"code": -404}), "test").unwrap_err();
        assert_eq!(missing.exit_code, 5);
        let risk =
            check_api_code(&json!({"code": -412, "message": "请求被拦截"}), "test").unwrap_err();
        assert_eq!(risk.exit_code, 4);
    }
}
