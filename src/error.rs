//! Error types and validation diagnostics for `rmcp-codemode`.

use std::fmt;

/// Top-level error type returned by `rmcp-codemode` operations.
#[derive(Debug, thiserror::Error)]
pub enum CodeModeError {
    /// One or more structural validation errors were detected in the tool catalog.
    #[error("catalog validation failed with {} error(s): {}", .0.len(), format_validation_errors(.0))]
    Validation(Vec<ValidationError>),

    /// An error occurred while converting JSON Schema to TypeScript declarations.
    #[error("schema conversion error: {0}")]
    Schema(String),

    /// An error occurred while executing user JavaScript in the sandbox.
    #[error("code execution error ({kind}): {message}")]
    Execution {
        /// Structured category of execution failure.
        kind: ExecutionErrorKind,
        /// Human-readable error message.
        message: String,
    },

    /// An error occurred while rendering an output template.
    #[error("output rendering error: {0}")]
    Render(String),

    /// Underlying `rmcp` protocol or handler error.
    #[error("rmcp error: {0}")]
    Mcp(#[from] rmcp::ErrorData),
}

fn format_validation_errors(errors: &[ValidationError]) -> String {
    errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ")
}

/// Structural validation errors discovered when building or validating a tool catalog.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ValidationError {
    /// Two distinct MCP tools normalized to the exact same sanitized JavaScript/TypeScript path.
    #[error(
        "identifier collision: tools '{first_tool}' and '{second_tool}' both map to '{sanitized_path}'"
    )]
    IdentifierCollision {
        /// First colliding MCP tool name.
        first_tool: String,
        /// Second colliding MCP tool name.
        second_tool: String,
        /// Sanitized JavaScript/TypeScript path they both mapped to.
        sanitized_path: String,
    },

    /// One tool's sanitized path is a strict prefix of another tool's path, so a node would
    /// need to act simultaneously as both a function and a nested namespace.
    #[error(
        "namespace path collision: tool '{prefix_tool}' ('{prefix_path}') conflicts with nested tool '{nested_tool}' ('{nested_path}')"
    )]
    NamespacePathCollision {
        /// Tool whose path acts as a prefix.
        prefix_tool: String,
        /// Sanitized path of the prefix tool.
        prefix_path: String,
        /// Nested tool under that prefix.
        nested_tool: String,
        /// Sanitized path of the nested tool.
        nested_path: String,
    },

    /// A tool is marked searchable (`search = true`) but callable neither directly (`direct = false`)
    /// nor in Code Mode (`code_mode = false`).
    #[error(
        "unreachable searchable tool '{tool}': exposure has search=true while direct=false and code_mode=false"
    )]
    UnreachableSearchableTool {
        /// MCP tool name with the invalid exposure combination.
        tool: String,
    },

    /// A `$ref` pointer inside a tool's input or output JSON Schema could not be resolved.
    #[error("dangling JSON Schema $ref '{reference}' in tool '{tool}' ({schema_kind})")]
    DanglingSchemaRef {
        /// MCP tool name containing the dangling reference.
        tool: String,
        /// Either `"input_schema"` or `"output_schema"`.
        schema_kind: &'static str,
        /// Unresolved `$ref` string.
        reference: String,
    },

    /// The configured root namespace is not a valid JavaScript/TypeScript identifier.
    #[error("invalid root namespace '{namespace}': must be a valid non-reserved JS/TS identifier")]
    InvalidRootNamespace {
        /// The invalid root namespace string.
        namespace: String,
    },
}

/// Categorized failure reason for a sandboxed JavaScript execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionErrorKind {
    /// Execution exceeded the configured wall-clock timeout.
    Timeout,
    /// Execution was cancelled by the MCP client's `CancellationToken`.
    Cancelled,
    /// Execution exceeded the configured QuickJS interrupt step budget.
    StepLimit,
    /// Execution exceeded the configured QuickJS heap memory limit.
    MemoryLimit,
    /// Script exceeded the maximum number of MCP tool invocations per run.
    ToolCallLimit,
    /// A tool invocation was blocked by a sandbox policy guard (`read_only_only` or `deny_destructive`).
    PolicyDenied,
    /// JavaScript syntax error while parsing the submitted code.
    SyntaxError,
    /// Uncaught runtime JavaScript exception.
    RuntimeError,
    /// An invoked MCP tool returned an error.
    ToolError,
    /// Internal runtime or bridge failure.
    Internal,
}

impl fmt::Display for ExecutionErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Self::Timeout => "timeout",
            Self::Cancelled => "cancelled",
            Self::StepLimit => "step_limit",
            Self::MemoryLimit => "memory_limit",
            Self::ToolCallLimit => "tool_call_limit",
            Self::PolicyDenied => "policy_denied",
            Self::SyntaxError => "syntax_error",
            Self::RuntimeError => "runtime_error",
            Self::ToolError => "tool_error",
            Self::Internal => "internal",
        };
        f.write_str(s)
    }
}
