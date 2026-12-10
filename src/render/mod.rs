//! Output rendering abstractions for `search_tools` and `execute_code`.
//!
//! By default (when the `templates` feature is enabled), [`AskamaRenderer`] renders
//! compile-time checked Jinja-style templates optimized for LLM comprehension.
//! Users may also implement [`OutputRenderer`] to supply custom formatting.

#[cfg(feature = "templates")]
pub mod askama;

use crate::config::RenderConfig;
use crate::error::CodeModeError;
use crate::runtime::ExecuteOutput;

#[cfg(feature = "templates")]
pub use self::askama::AskamaRenderer;

/// Summary row for a single tool in a `concise` search response.
#[derive(Debug, Clone)]
pub struct ConciseToolView {
    /// Original MCP tool name.
    pub mcp_name: String,
    /// Sanitized JS/TS path including root namespace (e.g. `"tools.github.pr.create"`).
    pub js_path: String,
    /// Single-line description fallback (`"(no description)"` when absent).
    pub description: String,
    /// Short annotation badges (e.g. `["read-only", "idempotent"]`).
    pub annotation_badges: Vec<String>,
}

/// View model passed to [`OutputRenderer::render_search_concise`].
#[derive(Debug, Clone)]
pub struct SearchConciseView {
    /// Normalized group prefix if a group filter was applied.
    pub group: Option<String>,
    /// Matched tool summaries truncated to `limit`.
    pub matched: Vec<ConciseToolView>,
    /// Total matched tool count prior to truncation.
    pub total_matched: usize,
    /// Requested exact tool names that were not found.
    pub not_found: Vec<String>,
    /// Available top-level groups for hint display when no results match.
    pub available_groups: Vec<String>,
    /// Configured `search_tools` meta-tool name.
    pub search_tool_name: String,
    /// Configured `execute_code` meta-tool name.
    pub execute_tool_name: String,
}

/// View model passed to [`OutputRenderer::render_search_detailed`].
#[derive(Debug, Clone)]
pub struct SearchDetailedView {
    /// Number of matched tools included in `dts`.
    pub matched_count: usize,
    /// Total matched tool count prior to truncation.
    pub total_matched: usize,
    /// Generated deduplicated TypeScript `.d.ts` declarations.
    pub dts: String,
    /// Requested exact tool names that were not found.
    pub not_found: Vec<String>,
    /// Available top-level groups for hint display when no results match.
    pub available_groups: Vec<String>,
    /// Configured `execute_code` meta-tool name.
    pub execute_tool_name: String,
}

/// Pluggable renderer converting search and execution results into agent-facing text.
pub trait OutputRenderer: Send + Sync {
    /// Renders a `concise` `search_tools` response.
    fn render_search_concise(&self, view: &SearchConciseView) -> Result<String, CodeModeError>;

    /// Renders a `detailed` (`d.ts`) `search_tools` response.
    fn render_search_detailed(&self, view: &SearchDetailedView) -> Result<String, CodeModeError>;

    /// Renders an `execute_code` response (both success and failure, including captured `console.*` logs).
    fn render_execute(
        &self,
        output: &ExecuteOutput,
        execute_tool_name: &str,
        config: &RenderConfig,
    ) -> Result<String, CodeModeError>;
}

/// Formats `result` as JSON and enforces [`RenderConfig::max_result_bytes`] on a valid UTF-8 boundary.
pub(crate) fn format_result_json(result: &serde_json::Value, config: &RenderConfig) -> String {
    let json = if config.pretty_json_result {
        serde_json::to_string_pretty(result).unwrap_or_else(|_| "null".to_string())
    } else {
        serde_json::to_string(result).unwrap_or_else(|_| "null".to_string())
    };

    let limit = config.max_result_bytes;
    if limit == 0 || json.len() <= limit {
        return json;
    }

    let mut cut = limit;
    while cut > 0 && !json.is_char_boundary(cut) {
        cut -= 1;
    }
    format!(
        "{}\n... [truncated: showing {cut} of {} bytes; narrow your script's return value]",
        &json[..cut],
        json.len()
    )
}

/// Lightweight plain-text fallback renderer used when the `templates` feature is disabled.
#[derive(Debug, Default, Clone, Copy)]
pub struct PlainTextRenderer;

impl OutputRenderer for PlainTextRenderer {
    fn render_search_concise(&self, view: &SearchConciseView) -> Result<String, CodeModeError> {
        if view.matched.is_empty() {
            let mut out = match &view.group {
                Some(group) => {
                    format!("Tools in group `{group}` (0 of {} shown):\n\n", view.total_matched)
                }
                None => format!("Matched 0 of {} tool(s):\n\n", view.total_matched),
            };
            out.push_str("No matching tools found.");
            if !view.available_groups.is_empty() {
                out.push_str(&format!(" Available groups: {}.", view.available_groups.join(", ")));
            }
            if !view.not_found.is_empty() {
                out.push_str(&format!("\nNot found: {}", view.not_found.join(", ")));
            }
            return Ok(out);
        }

        let mut out =
            format!("Matched {} of {} tool(s):\n", view.matched.len(), view.total_matched);
        for t in &view.matched {
            out.push_str(&format!("- `{}`: {}\n", t.js_path, t.description));
        }
        if !view.not_found.is_empty() {
            out.push_str(&format!("Not found: {}\n", view.not_found.join(", ")));
        }
        Ok(out)
    }

    fn render_search_detailed(&self, view: &SearchDetailedView) -> Result<String, CodeModeError> {
        if view.matched_count == 0 {
            let mut out = String::from("No matching tools found.");
            if !view.available_groups.is_empty() {
                out.push_str(&format!(" Available groups: {}.", view.available_groups.join(", ")));
            }
            if !view.not_found.is_empty() {
                out.push_str(&format!(" Not found: {}.", view.not_found.join(", ")));
            }
            return Ok(out);
        }
        Ok(format!("```ts\n{}\n```", view.dts))
    }

    fn render_execute(
        &self,
        output: &ExecuteOutput,
        _execute_tool_name: &str,
        config: &RenderConfig,
    ) -> Result<String, CodeModeError> {
        let mut out = String::new();
        if output.ok {
            let json = format_result_json(&output.result, config);
            out.push_str(&format!("Result:\n```json\n{json}\n```\n"));
        } else if let Some(err) = &output.error {
            out.push_str(&format!("Error ({}): {}\n", err.kind, err.message));
        }
        if !output.logs.is_empty() {
            out.push_str("\nLogs:\n");
            for entry in &output.logs {
                out.push_str(&format!("[{}] {}\n", entry.level, entry.message));
            }
        }
        Ok(out)
    }
}
