//! Streaming chat completions for the two wire protocols the control plane
//! knows: OpenAI-compatible (`/chat/completions`) and Anthropic (`/messages`).
//!
//! Everything above [`stream`] is pure: request bodies and incremental events are
//! built from `serde_json::Value`, so the protocol shape is unit-testable without
//! a network. [`stream`] performs the HTTP call, maps status codes onto stable
//! error codes, and decodes SSE.

use std::collections::VecDeque;

use futures::stream::BoxStream;
use futures::StreamExt;
use hc_gateway::PipelineError;
use serde_json::{json, Value};

use crate::provider::{Protocol, ResolvedProvider};
use crate::sse::{SseEvent, SseParser};

pub const ERROR_AUTH: &str = "PROVIDER_AUTH_FAILED";
pub const ERROR_HTTP: &str = "PROVIDER_HTTP_ERROR";
pub const ERROR_UNREACHABLE: &str = "PROVIDER_UNREACHABLE";
pub const ERROR_STREAM: &str = "PROVIDER_STREAM_ERROR";

/// Anthropic requires `max_tokens`; OpenAI accepts its absence.
const ANTHROPIC_DEFAULT_MAX_TOKENS: u32 = 4096;
const ANTHROPIC_VERSION: &str = "2023-06-01";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
}

impl Role {
    fn as_str(self) -> &'static str {
        match self {
            Role::System => "system",
            Role::User => "user",
            Role::Assistant => "assistant",
            Role::Tool => "tool",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    /// Raw JSON arguments exactly as streamed (possibly empty for a bare call).
    pub arguments: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage {
    pub role: Role,
    pub content: String,
    pub tool_calls: Vec<ToolCall>,
    pub tool_call_id: Option<String>,
}

impl ChatMessage {
    fn plain(role: Role, content: impl Into<String>) -> Self {
        ChatMessage {
            role,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: None,
        }
    }

    pub fn system(content: impl Into<String>) -> Self {
        Self::plain(Role::System, content)
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self::plain(Role::User, content)
    }

    pub fn assistant(content: impl Into<String>) -> Self {
        Self::plain(Role::Assistant, content)
    }

    /// An assistant turn that requested tools (`content` is what it said first).
    pub fn assistant_tool_calls(content: impl Into<String>, tool_calls: Vec<ToolCall>) -> Self {
        ChatMessage {
            role: Role::Assistant,
            content: content.into(),
            tool_calls,
            tool_call_id: None,
        }
    }

    /// A tool result addressed to one call id.
    pub fn tool_result(tool_call_id: impl Into<String>, content: impl Into<String>) -> Self {
        ChatMessage {
            role: Role::Tool,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: Some(tool_call_id.into()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LlmRequest {
    pub model: String,
    pub system: Option<String>,
    pub messages: Vec<ChatMessage>,
    pub tools: Vec<ToolSpec>,
    pub temperature: Option<f64>,
    pub max_tokens: Option<u32>,
}

/// One incremental unit decoded from a provider stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LlmEvent {
    Text(String),
    Thinking(String),
    ToolCall {
        index: usize,
        id: Option<String>,
        name: Option<String>,
        arguments: String,
    },
    Finish {
        reason: Option<String>,
    },
}

fn openai_message(message: &ChatMessage) -> Value {
    match message.role {
        Role::Tool => json!({
            "role": "tool",
            "tool_call_id": message.tool_call_id.clone().unwrap_or_default(),
            "content": message.content,
        }),
        Role::Assistant if !message.tool_calls.is_empty() => json!({
            "role": "assistant",
            "content": if message.content.is_empty() { Value::Null } else { json!(message.content) },
            "tool_calls": message
                .tool_calls
                .iter()
                .map(|call| json!({
                    "id": call.id,
                    "type": "function",
                    "function": { "name": call.name, "arguments": call.arguments },
                }))
                .collect::<Vec<_>>(),
        }),
        other => json!({ "role": other.as_str(), "content": message.content }),
    }
}

/// OpenAI-compatible request body (`ChatOpenAI` with `stream=True`).
pub fn openai_body(provider: &ResolvedProvider, request: &LlmRequest) -> Value {
    let mut messages: Vec<Value> = Vec::new();
    if let Some(system) = &request.system {
        messages.push(json!({ "role": "system", "content": system }));
    }
    messages.extend(request.messages.iter().map(openai_message));

    let mut body = json!({
        "model": request.model,
        "messages": messages,
        "stream": true,
    });
    if let Some(temperature) = request.temperature {
        body["temperature"] = json!(temperature);
    }
    if let Some(max_tokens) = request.max_tokens {
        body["max_tokens"] = json!(max_tokens);
    }
    if !request.tools.is_empty() {
        body["tools"] = Value::Array(
            request
                .tools
                .iter()
                .map(|tool| {
                    json!({
                        "type": "function",
                        "function": {
                            "name": tool.name,
                            "description": tool.description,
                            "parameters": tool.parameters,
                        },
                    })
                })
                .collect(),
        );
        body["tool_choice"] = json!("auto");
    }
    if provider.stream_usage {
        body["stream_options"] = json!({ "include_usage": true });
    }
    body
}

/// Anthropic message list. Consecutive tool results are merged into one `user`
/// message because the Messages API expects all `tool_result` blocks of a tool
/// round in a single turn.
fn anthropic_messages(messages: &[ChatMessage]) -> Vec<Value> {
    let mut out = Vec::new();
    let mut index = 0;
    while index < messages.len() {
        match messages[index].role {
            Role::System => index += 1,
            Role::Tool => {
                let mut blocks = Vec::new();
                while index < messages.len() && messages[index].role == Role::Tool {
                    blocks.push(json!({
                        "type": "tool_result",
                        "tool_use_id": messages[index].tool_call_id.clone().unwrap_or_default(),
                        "content": messages[index].content,
                    }));
                    index += 1;
                }
                out.push(json!({ "role": "user", "content": blocks }));
            }
            Role::Assistant => {
                let mut blocks = Vec::new();
                if !messages[index].content.is_empty() {
                    blocks.push(json!({
                        "type": "text",
                        "text": messages[index].content,
                    }));
                }
                for call in &messages[index].tool_calls {
                    let input: Value = serde_json::from_str(&call.arguments)
                        .unwrap_or_else(|_| Value::Object(Default::default()));
                    blocks.push(json!({
                        "type": "tool_use",
                        "id": call.id,
                        "name": call.name,
                        "input": input,
                    }));
                }
                if blocks.is_empty() {
                    blocks.push(json!({ "type": "text", "text": "" }));
                }
                out.push(json!({ "role": "assistant", "content": blocks }));
                index += 1;
            }
            Role::User => {
                out.push(json!({
                    "role": "user",
                    "content": messages[index].content,
                }));
                index += 1;
            }
        }
    }
    out
}

/// Anthropic Messages API body.
pub fn anthropic_body(provider: &ResolvedProvider, request: &LlmRequest) -> Value {
    let _ = provider;
    let mut body = json!({
        "model": request.model,
        "max_tokens": request.max_tokens.unwrap_or(ANTHROPIC_DEFAULT_MAX_TOKENS),
        "messages": anthropic_messages(&request.messages),
        "stream": true,
    });
    if let Some(system) = &request.system {
        body["system"] = json!(system);
    }
    if let Some(temperature) = request.temperature {
        body["temperature"] = json!(temperature);
    }
    if !request.tools.is_empty() {
        body["tools"] = Value::Array(
            request
                .tools
                .iter()
                .map(|tool| {
                    json!({
                        "name": tool.name,
                        "description": tool.description,
                        "input_schema": tool.parameters,
                    })
                })
                .collect(),
        );
    }
    body
}

fn json_string(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

fn openai_delta_events(delta: &Value) -> Vec<LlmEvent> {
    let mut events = Vec::new();
    if let Some(text) = json_string(delta.get("content")) {
        events.push(LlmEvent::Text(text));
    }
    for key in ["reasoning_content", "reasoning"] {
        if let Some(note) = json_string(delta.get(key)) {
            events.push(LlmEvent::Thinking(note));
            break;
        }
    }
    if let Some(calls) = delta.get("tool_calls").and_then(Value::as_array) {
        for (position, call) in calls.iter().enumerate() {
            let index = call
                .get("index")
                .and_then(Value::as_u64)
                .map(|value| value as usize)
                .unwrap_or(position);
            let function = call.get("function");
            events.push(LlmEvent::ToolCall {
                index,
                id: json_string(call.get("id")),
                name: function.and_then(|body| json_string(body.get("name"))),
                arguments: function
                    .and_then(|body| body.get("arguments"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            });
        }
    }
    events
}

/// Decode one OpenAI SSE payload (`data:` line, already unwrapped).
pub fn openai_events(data: &str) -> Vec<LlmEvent> {
    let Ok(value) = serde_json::from_str::<Value>(data) else {
        return Vec::new();
    };
    let mut events = Vec::new();
    if let Some(choice) = value.get("choices").and_then(|choices| choices.get(0)) {
        if let Some(delta) = choice.get("delta") {
            events.extend(openai_delta_events(delta));
        }
        if let Some(reason) = json_string(choice.get("finish_reason")) {
            events.push(LlmEvent::Finish {
                reason: Some(reason),
            });
        }
    }
    events
}

/// Decode one Anthropic SSE frame.
pub fn anthropic_events(event: Option<&str>, data: &str) -> Vec<LlmEvent> {
    let Ok(value) = serde_json::from_str::<Value>(data) else {
        return Vec::new();
    };
    let kind = event
        .map(str::to_string)
        .or_else(|| json_string(value.get("type")))
        .unwrap_or_default();
    let index = value
        .get("index")
        .and_then(Value::as_u64)
        .map(|value| value as usize)
        .unwrap_or(0);
    match kind.as_str() {
        "content_block_start" => {
            let block = value.get("content_block").cloned().unwrap_or(Value::Null);
            if json_string(block.get("type")).as_deref() == Some("tool_use") {
                vec![LlmEvent::ToolCall {
                    index,
                    id: json_string(block.get("id")),
                    name: json_string(block.get("name")),
                    arguments: String::new(),
                }]
            } else {
                Vec::new()
            }
        }
        "content_block_delta" => {
            let delta = value.get("delta").cloned().unwrap_or(Value::Null);
            match json_string(delta.get("type")).as_deref() {
                Some("text_delta") => json_string(delta.get("text"))
                    .map(|text| vec![LlmEvent::Text(text)])
                    .unwrap_or_default(),
                Some("thinking_delta") => json_string(delta.get("thinking"))
                    .map(|note| vec![LlmEvent::Thinking(note)])
                    .unwrap_or_default(),
                Some("input_json_delta") => vec![LlmEvent::ToolCall {
                    index,
                    id: None,
                    name: None,
                    arguments: delta
                        .get("partial_json")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                }],
                _ => Vec::new(),
            }
        }
        "message_delta" => value
            .get("delta")
            .and_then(|delta| json_string(delta.get("stop_reason")))
            .map(|reason| {
                vec![LlmEvent::Finish {
                    reason: Some(reason),
                }]
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

fn openai_url(provider: &ResolvedProvider) -> String {
    format!(
        "{}/chat/completions",
        provider.base_url.trim_end_matches('/')
    )
}

fn anthropic_url(provider: &ResolvedProvider) -> String {
    let base = provider.base_url.trim_end_matches('/');
    if base.ends_with("/v1") {
        format!("{base}/messages")
    } else {
        format!("{base}/v1/messages")
    }
}

fn truncate(raw: &str, limit: usize) -> String {
    let text: String = raw.chars().take(limit).collect();
    if raw.chars().count() > limit {
        format!("{text}…")
    } else {
        text
    }
}

fn send_error(err: reqwest::Error) -> PipelineError {
    PipelineError::new(ERROR_UNREACHABLE, format!("无法连接模型服务：{err}"))
}

fn provider_error_message(value: &Value) -> Option<String> {
    let error = value.get("error")?;
    if let Some(message) = json_string(error.get("message")) {
        return Some(message);
    }
    json_string(error.get("type"))
}

enum Decoded {
    Events(Vec<LlmEvent>),
    Done,
    Error(String),
}

fn decode_event(protocol: Protocol, event: &SseEvent) -> Decoded {
    let data = event.data.trim();
    if protocol == Protocol::OpenAi && data == "[DONE]" {
        return Decoded::Done;
    }
    if let Ok(value) = serde_json::from_str::<Value>(data) {
        let is_error = match protocol {
            Protocol::OpenAi => value.get("error").is_some(),
            Protocol::Anthropic => {
                json_string(value.get("type")).as_deref() == Some("error")
                    || event.event.as_deref() == Some("error")
            }
        };
        if is_error {
            let message = provider_error_message(&value)
                .unwrap_or_else(|| truncate(&event.data, 500).to_string());
            return Decoded::Error(format!("模型服务返回错误：{message}"));
        }
    }
    match protocol {
        Protocol::OpenAi => Decoded::Events(openai_events(data)),
        Protocol::Anthropic => Decoded::Events(anthropic_events(event.event.as_deref(), data)),
    }
}

/// Open one streaming completion. Failures *before* the first byte (bad URL,
/// auth, HTTP status) are returned as `Err`; failures after that arrive as `Err`
/// items inside the stream.
pub async fn stream(
    client: &reqwest::Client,
    provider: &ResolvedProvider,
    request: LlmRequest,
) -> Result<BoxStream<'static, Result<LlmEvent, PipelineError>>, PipelineError> {
    let (url, body) = match provider.protocol {
        Protocol::OpenAi => (openai_url(provider), openai_body(provider, &request)),
        Protocol::Anthropic => (anthropic_url(provider), anthropic_body(provider, &request)),
    };

    let mut builder = client
        .post(&url)
        .header("accept", "text/event-stream")
        .json(&body);
    for (key, value) in &provider.headers {
        builder = builder.header(key, value);
    }
    builder = match provider.protocol {
        Protocol::OpenAi => builder.bearer_auth(&provider.api_key),
        Protocol::Anthropic => builder
            .header("x-api-key", &provider.api_key)
            .header("anthropic-version", ANTHROPIC_VERSION),
    };

    let response = builder.send().await.map_err(send_error)?;
    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        let code = match status.as_u16() {
            401 | 403 => ERROR_AUTH,
            _ => ERROR_HTTP,
        };
        return Err(PipelineError::new(
            code,
            format!(
                "模型服务返回 HTTP {}：{}",
                status.as_u16(),
                truncate(body.trim(), 500)
            ),
        ));
    }

    let protocol = provider.protocol;
    let stream = futures::stream::unfold(
        (
            response,
            SseParser::new(),
            protocol,
            VecDeque::<Result<LlmEvent, PipelineError>>::new(),
            false,
        ),
        |(mut response, mut parser, protocol, mut queue, mut done)| async move {
            loop {
                if let Some(item) = queue.pop_front() {
                    return Some((item, (response, parser, protocol, queue, done)));
                }
                if done {
                    return None;
                }
                match response.chunk().await {
                    Ok(Some(chunk)) => {
                        for event in parser.push(&chunk) {
                            match decode_event(protocol, &event) {
                                Decoded::Events(events) => {
                                    queue.extend(events.into_iter().map(Ok));
                                }
                                Decoded::Done => done = true,
                                Decoded::Error(message) => {
                                    queue.push_back(Err(PipelineError::new(ERROR_STREAM, message)));
                                    done = true;
                                }
                            }
                        }
                    }
                    Ok(None) => return None,
                    Err(err) => {
                        return Some((
                            Err(PipelineError::new(
                                ERROR_STREAM,
                                format!("读取模型流失败：{err}"),
                            )),
                            (response, parser, protocol, queue, true),
                        ));
                    }
                }
            }
        },
    )
    .boxed();
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::ResolvedProvider;

    fn provider(protocol: Protocol, stream_usage: bool) -> ResolvedProvider {
        ResolvedProvider {
            name: "p".into(),
            protocol,
            base_url: "https://api.example.test/v1".into(),
            api_key: "sk-test".into(),
            headers: Default::default(),
            model: "m1".into(),
            temperature: None,
            max_tokens: None,
            stream_usage,
        }
    }

    fn request() -> LlmRequest {
        LlmRequest {
            model: "m1".into(),
            system: Some("你是助手".into()),
            messages: vec![
                ChatMessage::user("你好"),
                ChatMessage::assistant_tool_calls(
                    "",
                    vec![ToolCall {
                        id: "c1".into(),
                        name: "echo".into(),
                        arguments: r#"{"text":"hi"}"#.into(),
                    }],
                ),
                ChatMessage::tool_result("c1", "hi"),
            ],
            tools: vec![ToolSpec {
                name: "echo".into(),
                description: "回显".into(),
                parameters: json!({"type": "object"}),
            }],
            temperature: Some(0.3),
            max_tokens: Some(512),
        }
    }

    #[test]
    fn openai_body_carries_system_history_and_tools() {
        let body = openai_body(&provider(Protocol::OpenAi, true), &request());
        assert_eq!(body["model"], "m1");
        assert_eq!(body["stream"], true);
        assert_eq!(body["temperature"], 0.3);
        assert_eq!(body["max_tokens"], 512);
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"][0]["content"], "你是助手");
        assert_eq!(body["messages"][1]["content"], "你好");
        assert_eq!(
            body["messages"][2]["tool_calls"][0]["function"]["name"],
            "echo"
        );
        assert_eq!(body["messages"][3]["role"], "tool");
        assert_eq!(body["messages"][3]["tool_call_id"], "c1");
        assert_eq!(body["tools"][0]["function"]["name"], "echo");
        assert_eq!(body["tool_choice"], "auto");
        assert_eq!(body["stream_options"]["include_usage"], true);

        // Opt-in only: strict OpenAI-compatible relays must not see the field.
        let body = openai_body(&provider(Protocol::OpenAi, false), &request());
        assert!(body.get("stream_options").is_none());
    }

    #[test]
    fn anthropic_body_uses_system_field_and_tool_blocks() {
        let body = anthropic_body(&provider(Protocol::Anthropic, false), &request());
        assert_eq!(body["system"], "你是助手");
        assert_eq!(body["max_tokens"], 512);
        assert_eq!(body["stream"], true);
        assert_eq!(body["messages"][0]["role"], "user");
        assert_eq!(body["messages"][1]["content"][0]["type"], "tool_use");
        assert_eq!(body["messages"][1]["content"][0]["input"]["text"], "hi");
        assert_eq!(body["messages"][2]["content"][0]["type"], "tool_result");
        assert_eq!(body["messages"][2]["content"][0]["tool_use_id"], "c1");
        assert_eq!(body["tools"][0]["input_schema"]["type"], "object");
    }

    #[test]
    fn anthropic_defaults_max_tokens_when_absent() {
        let mut req = request();
        req.max_tokens = None;
        let body = anthropic_body(&provider(Protocol::Anthropic, false), &req);
        assert_eq!(body["max_tokens"], ANTHROPIC_DEFAULT_MAX_TOKENS);
    }

    #[test]
    fn openai_events_decode_text_reasoning_and_tool_deltas() {
        let text = openai_events(r#"{"choices":[{"delta":{"content":"你"}}]}"#);
        assert_eq!(text, vec![LlmEvent::Text("你".into())]);

        let reasoning =
            openai_events(r#"{"choices":[{"delta":{"reasoning_content":"想","content":"好"}}]}"#);
        assert_eq!(
            reasoning,
            vec![LlmEvent::Text("好".into()), LlmEvent::Thinking("想".into())]
        );

        let tool = openai_events(
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","function":{"name":"echo","arguments":"{\"te"}}]}}]}"#,
        );
        assert_eq!(
            tool,
            vec![LlmEvent::ToolCall {
                index: 0,
                id: Some("c1".into()),
                name: Some("echo".into()),
                arguments: "{\"te".into(),
            }]
        );

        let finish = openai_events(r#"{"choices":[{"delta":{},"finish_reason":"stop"}]}"#);
        assert_eq!(
            finish,
            vec![LlmEvent::Finish {
                reason: Some("stop".into())
            }]
        );

        assert!(openai_events("not-json").is_empty());
    }

    #[test]
    fn anthropic_events_decode_tool_lifecycle() {
        let start = anthropic_events(
            Some("content_block_start"),
            r#"{"index":1,"content_block":{"type":"tool_use","id":"tu1","name":"echo"}}"#,
        );
        assert_eq!(
            start,
            vec![LlmEvent::ToolCall {
                index: 1,
                id: Some("tu1".into()),
                name: Some("echo".into()),
                arguments: String::new(),
            }]
        );

        let delta = anthropic_events(
            Some("content_block_delta"),
            r#"{"index":1,"delta":{"type":"input_json_delta","partial_json":"{\"tex"}}"#,
        );
        assert_eq!(
            delta,
            vec![LlmEvent::ToolCall {
                index: 1,
                id: None,
                name: None,
                arguments: "{\"tex".into(),
            }]
        );

        let text = anthropic_events(
            None,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"好"}}"#,
        );
        assert_eq!(text, vec![LlmEvent::Text("好".into())]);

        let finish = anthropic_events(
            Some("message_delta"),
            r#"{"delta":{"stop_reason":"end_turn"}}"#,
        );
        assert_eq!(
            finish,
            vec![LlmEvent::Finish {
                reason: Some("end_turn".into())
            }]
        );
    }

    #[test]
    fn urls_append_the_protocol_suffix_once() {
        let mut resolved = provider(Protocol::OpenAi, false);
        assert_eq!(
            openai_url(&resolved),
            "https://api.example.test/v1/chat/completions"
        );
        resolved.base_url = "https://api.anthropic.com".into();
        assert_eq!(
            anthropic_url(&resolved),
            "https://api.anthropic.com/v1/messages"
        );
        resolved.base_url = "https://api.anthropic.com/v1".into();
        assert_eq!(
            anthropic_url(&resolved),
            "https://api.anthropic.com/v1/messages"
        );
    }

    #[test]
    fn decode_event_surfaces_provider_errors_and_done() {
        let done = SseEvent {
            event: None,
            data: "[DONE]".into(),
        };
        assert!(matches!(
            decode_event(Protocol::OpenAi, &done),
            Decoded::Done
        ));
        let error = SseEvent {
            event: Some("error".into()),
            data: r#"{"type":"error","error":{"type":"overloaded_error","message":"busy"}}"#.into(),
        };
        match decode_event(Protocol::Anthropic, &error) {
            Decoded::Error(message) => assert!(message.contains("busy")),
            _ => panic!("expected provider error"),
        }
    }
}
