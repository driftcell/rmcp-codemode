//! Compile-time checked Askama template renderer for agent-friendly text output.

use askama::Template;

use crate::config::RenderConfig;
use crate::error::CodeModeError;
use crate::render::{ConciseToolView, OutputRenderer, SearchConciseView, SearchDetailedView};
use crate::runtime::{ConsoleEntry, ExecuteOutput};

#[derive(Template)]
#[template(path = "search_concise.txt", escape = "none")]
struct SearchConciseTemplate<'a> {
    group: Option<&'a str>,
    matched: &'a [ConciseToolView],
    total_matched: usize,
    not_found: &'a [String],
    available_groups: &'a [String],
    search_tool_name: &'a str,
    execute_tool_name: &'a str,
}

#[derive(Template)]
#[template(path = "search_detailed.txt", escape = "none")]
struct SearchDetailedTemplate<'a> {
    matched_count: usize,
    total_matched: usize,
    dts: &'a str,
    not_found: &'a [String],
    available_groups: &'a [String],
    execute_tool_name: &'a str,
}

#[derive(Template)]
#[template(path = "execute_result.txt", escape = "none")]
struct ExecuteResultTemplate<'a> {
    ok: bool,
    duration_ms: u64,
    tool_calls: usize,
    result_json: String,
    result_is_null: bool,
    error_kind: String,
    error_message: &'a str,
    error_stack: Option<&'a str>,
    logs: &'a [ConsoleEntry],
    logs_truncated: bool,
    execute_tool_name: &'a str,
}

/// Default [`OutputRenderer`] backed by compile-time Askama templates.
#[derive(Debug, Default, Clone, Copy)]
pub struct AskamaRenderer;

impl OutputRenderer for AskamaRenderer {
    fn render_search_concise(&self, view: &SearchConciseView) -> Result<String, CodeModeError> {
        let tpl = SearchConciseTemplate {
            group: view.group.as_deref(),
            matched: &view.matched,
            total_matched: view.total_matched,
            not_found: &view.not_found,
            available_groups: &view.available_groups,
            search_tool_name: &view.search_tool_name,
            execute_tool_name: &view.execute_tool_name,
        };
        tpl.render().map_err(|e| CodeModeError::Render(e.to_string()))
    }

    fn render_search_detailed(&self, view: &SearchDetailedView) -> Result<String, CodeModeError> {
        let tpl = SearchDetailedTemplate {
            matched_count: view.matched_count,
            total_matched: view.total_matched,
            dts: &view.dts,
            not_found: &view.not_found,
            available_groups: &view.available_groups,
            execute_tool_name: &view.execute_tool_name,
        };
        tpl.render().map_err(|e| CodeModeError::Render(e.to_string()))
    }

    fn render_execute(
        &self,
        output: &ExecuteOutput,
        execute_tool_name: &str,
        config: &RenderConfig,
    ) -> Result<String, CodeModeError> {
        let result_json = if config.pretty_json_result {
            serde_json::to_string_pretty(&output.result).unwrap_or_else(|_| "null".to_string())
        } else {
            serde_json::to_string(&output.result).unwrap_or_else(|_| "null".to_string())
        };

        let (error_kind, error_message, error_stack) = match &output.error {
            Some(err) => (err.kind.to_string(), err.message.as_str(), err.stack.as_deref()),
            None => (String::new(), "", None),
        };

        let tpl = ExecuteResultTemplate {
            ok: output.ok,
            duration_ms: output.duration_ms,
            tool_calls: output.tool_calls,
            result_json,
            result_is_null: output.result.is_null(),
            error_kind,
            error_message,
            error_stack,
            logs: &output.logs,
            logs_truncated: output.logs_truncated,
            execute_tool_name,
        };
        tpl.render().map_err(|e| CodeModeError::Render(e.to_string()))
    }
}
