//! Built-in tools for the native pipeline.
//!
//! Only two side-effect-free tools ship today: `current_time` and `echo`. They
//! exist so the tool-call loop and the idea of a callable catalogue are real
//! code paths rather than placeholders. Dangerous tools (filesystem, shell,
//! browser) arrive via [`NativeTool::requires_approval`], which the agent loop
//! turns into a HITL card before anything executes.

use hc_gateway::PipelineError;
use serde_json::{json, Value};

use crate::llm::ToolSpec;

pub const ERROR_TOOL_FAILED: &str = "TOOL_FAILED";

pub trait NativeTool: Send + Sync {
    fn name(&self) -> &'static str;
    fn description(&self) -> &'static str;
    /// JSON Schema handed to the model.
    fn parameters(&self) -> Value;
    /// When true the agent loop emits a `Chunk::Approval` and waits for a human.
    fn requires_approval(&self) -> bool {
        false
    }
    fn run(&self, args: &Value) -> Result<String, PipelineError>;

    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.name().to_string(),
            description: self.description().to_string(),
            parameters: self.parameters(),
        }
    }
}

pub struct ToolRegistry {
    tools: Vec<Box<dyn NativeTool>>,
}

impl ToolRegistry {
    pub fn new(tools: Vec<Box<dyn NativeTool>>) -> Self {
        ToolRegistry { tools }
    }

    /// The default catalogue exposed to every native turn.
    pub fn builtin() -> Self {
        ToolRegistry::new(vec![Box::new(CurrentTime), Box::new(Echo)])
    }

    pub fn specs(&self) -> Vec<ToolSpec> {
        self.tools.iter().map(|tool| tool.spec()).collect()
    }

    pub fn get(&self, name: &str) -> Option<&dyn NativeTool> {
        self.tools
            .iter()
            .find(|tool| tool.name() == name)
            .map(|tool| tool.as_ref())
    }

    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }
}

impl Default for ToolRegistry {
    fn default() -> Self {
        ToolRegistry::builtin()
    }
}

struct CurrentTime;

impl NativeTool for CurrentTime {
    fn name(&self) -> &'static str {
        "current_time"
    }

    fn description(&self) -> &'static str {
        "Return the current UTC time as an ISO-8601 string and a Unix timestamp."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {},
            "additionalProperties": false,
        })
    }

    fn run(&self, _args: &Value) -> Result<String, PipelineError> {
        let unix = hc_core::now_secs();
        Ok(json!({ "unix": unix, "utc": format_utc(unix) }).to_string())
    }
}

struct Echo;

impl NativeTool for Echo {
    fn name(&self) -> &'static str {
        "echo"
    }

    fn description(&self) -> &'static str {
        "Return the given text unchanged. Useful to verify the tool channel."
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": { "text": { "type": "string" } },
            "required": ["text"],
            "additionalProperties": false,
        })
    }

    fn run(&self, args: &Value) -> Result<String, PipelineError> {
        args.get("text")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| PipelineError::new(ERROR_TOOL_FAILED, "echo 需要字符串参数 text"))
    }
}

/// `YYYY-MM-DDTHH:MM:SSZ` in UTC (shared with `hc-core`).
pub use hc_core::time::format_utc;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_known_utc_timestamps() {
        assert_eq!(format_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_utc(1_700_000_000), "2023-11-14T22:13:20Z");
        assert_eq!(format_utc(1_709_164_800), "2024-02-29T00:00:00Z");
    }

    #[test]
    fn registry_exposes_both_builtins() {
        let registry = ToolRegistry::builtin();
        let names: Vec<String> = registry.specs().into_iter().map(|spec| spec.name).collect();
        assert_eq!(names, vec!["current_time", "echo"]);
        assert!(registry.get("current_time").is_some());
        assert!(registry.get("nope").is_none());
        assert!(!registry.is_empty());
    }

    #[test]
    fn echo_round_trips_and_rejects_bad_arguments() {
        let registry = ToolRegistry::builtin();
        let echo = registry.get("echo").expect("echo");
        assert_eq!(echo.run(&json!({"text": "hi"})).expect("echo"), "hi");
        let err = echo.run(&json!({})).expect_err("missing text");
        assert_eq!(err.code, ERROR_TOOL_FAILED);
    }

    #[test]
    fn current_time_reports_iso_and_unix() {
        let registry = ToolRegistry::builtin();
        let tool = registry.get("current_time").expect("time");
        let value: Value =
            serde_json::from_str(&tool.run(&json!({})).expect("time")).expect("json");
        assert!(value["unix"].as_i64().unwrap_or(0) > 0);
        assert_eq!(
            value["utc"].as_str().map(str::len),
            Some("2023-11-14T22:13:20Z".len())
        );
    }
}
