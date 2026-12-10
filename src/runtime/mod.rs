//! Sandboxed JavaScript execution abstractions and `rquickjs` runtime bridge.

pub mod console;
pub mod preprocess;
#[cfg(feature = "quickjs")]
pub mod quickjs;

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use rmcp::model::ToolAnnotations;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tokio_util::sync::CancellationToken;

use crate::config::ExecutionConfig;
use crate::error::ExecutionErrorKind;

#[cfg(feature = "quickjs")]
pub use quickjs::QuickJsExecutor;

/// Parameters accepted by the `execute_code` meta-tool.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct ExecuteCodeParams {
    /// JavaScript (or TypeScript with erasable type annotations) code body.
    /// Supports top-level `await`; return output with `return { ... }`.
    pub code: String,
}

/// Severity level for a captured `console.*` call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConsoleLevel {
    /// `console.log(...)`
    Log,
    /// `console.info(...)`
    Info,
    /// `console.warn(...)`
    Warn,
    /// `console.error(...)`
    Error,
    /// `console.debug(...)`
    Debug,
}

impl fmt::Display for ConsoleLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Self::Log => "log",
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Error => "error",
            Self::Debug => "debug",
        };
        f.write_str(s)
    }
}

/// A single captured `console.*` log line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsoleEntry {
    /// Log level (`log`, `info`, `warn`, `error`, `debug`).
    pub level: ConsoleLevel,
    /// Formatted message string.
    pub message: String,
}

/// Structured execution failure details returned inside [`ExecuteOutput`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecuteError {
    /// Categorized error kind.
    pub kind: ExecutionErrorKind,
    /// Human-readable error message.
    pub message: String,
    /// Optional JavaScript stack trace.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stack: Option<String>,
}

/// Complete outcome of a single `execute_code` invocation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecuteOutput {
    /// Whether the script completed without uncaught errors or resource violations.
    pub ok: bool,
    /// JSON value returned by the script's `return ...` statement (`null` on error or implicit return).
    pub result: Value,
    /// Failure details when `ok == false`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ExecuteError>,
    /// All `console.*` logs captured before completion or failure.
    pub logs: Vec<ConsoleEntry>,
    /// `true` if `console.*` output was truncated due to entry or byte limits.
    pub logs_truncated: bool,
    /// Wall-clock execution duration in milliseconds.
    pub duration_ms: u64,
    /// Number of MCP tool invocations attempted during this run.
    pub tool_calls: usize,
}

/// Metadata binding an authorized MCP tool into the JavaScript namespace tree.
#[derive(Debug, Clone)]
pub struct ToolBinding {
    /// Original MCP tool name passed to `ServerHandler::call_tool`.
    pub mcp_name: String,
    /// Sanitized path segments including root namespace (e.g. `["tools", "github", "create_pr"]`).
    pub path_segments: Vec<String>,
    /// Optional tool annotations used for sandbox policy enforcement (`read_only_only`, `deny_destructive`).
    pub annotations: Option<ToolAnnotations>,
}

/// Error returned by [`ToolInvoker::invoke`].
#[derive(Debug, Clone)]
pub struct ToolInvokeError {
    /// Categorized error kind (`ToolError`, `PolicyDenied`, `ToolCallLimit`, `Internal`).
    pub kind: ExecutionErrorKind,
    /// Error message surfaced into JavaScript as an `Error`.
    pub message: String,
}

/// Dyn-compatible async bridge invoked by the JS runtime whenever a script calls `tools.<...>(args)`.
pub trait ToolInvoker: Send + Sync {
    /// Invokes an MCP tool by its original name and returns its unpacked JSON value.
    fn invoke<'a>(
        &'a self,
        mcp_tool_name: &'a str,
        arguments: Option<Map<String, Value>>,
    ) -> Pin<Box<dyn Future<Output = Result<Value, ToolInvokeError>> + Send + 'a>>;
}

/// Pluggable JavaScript sandbox executor backing `execute_code`.
pub trait CodeExecutor: Send + Sync {
    /// Executes `code` with the given tool bindings, async invoker, resource limits,
    /// and cooperative cancellation token.
    fn execute<'a>(
        &'a self,
        code: &'a str,
        bindings: &'a [ToolBinding],
        invoker: Arc<dyn ToolInvoker>,
        config: &'a ExecutionConfig,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = ExecuteOutput> + Send + 'a>>;
}
