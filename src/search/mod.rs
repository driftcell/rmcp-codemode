//! Tool search abstractions and built-in BM25F implementation.

pub mod bm25f;
pub mod tokenizer;
#[cfg(feature = "search-zh")]
mod zh;

use rmcp::model::Tool;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub use bm25f::Bm25fSearcher;
pub use tokenizer::Tokenizer;

use crate::config::SearchFormat;

/// A single tool prepared for indexing by a [`ToolSearcher`].
#[derive(Debug, Clone)]
pub struct IndexedTool {
    /// Original `rmcp::model::Tool` declaration.
    pub tool: Tool,
    /// Sanitized JavaScript/TypeScript path including root namespace (e.g. `"tools.github.pr.create"`).
    pub js_path: String,
    /// Group segments without root namespace or final function name (e.g. `["github", "pr"]`).
    pub group_segments: Vec<String>,
}

/// Parameters accepted by the `search_tools` meta-tool.
#[derive(Debug, Default, Clone, Deserialize, Serialize, JsonSchema)]
pub struct SearchToolsParams {
    /// Keyword search query (BM25F). Also accepts glob patterns like `"github.pr.*"`.
    /// Non-blank text with no searchable terms returns zero hits; omit it to browse.
    #[serde(default)]
    pub query: Option<String>,
    /// Restrict search to a group prefix or glob, e.g. `"github"`, `"github.pr"`, `"github.pr.*"`.
    #[serde(default)]
    pub group: Option<String>,
    /// Fetch exact tools by MCP name or JS path, bypassing fuzzy ranking.
    #[serde(default)]
    pub tools: Option<Vec<String>>,
    /// Output verbosity: `"concise"` (default) or `"detailed"` (full `.d.ts`).
    #[serde(default)]
    pub format: Option<SearchFormat>,
    /// Maximum number of results to return.
    #[serde(default)]
    pub limit: Option<usize>,
}

/// Internal search query passed to [`ToolSearcher::search`].
#[derive(Debug, Default, Clone)]
pub struct SearchQuery {
    /// Optional keyword query string. Non-blank text with no searchable terms returns zero hits.
    pub query: Option<String>,
    /// Optional group prefix/glob filter.
    pub group: Option<String>,
    /// Optional exact tool name list.
    pub tools: Option<Vec<String>>,
    /// Optional result limit override.
    pub limit: Option<usize>,
}

/// A single ranked search hit.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchHit {
    /// Original MCP tool name.
    pub mcp_name: String,
    /// Sanitized JS/TS path including root namespace.
    pub js_path: String,
    /// Relevance score (higher is more relevant).
    pub score: f64,
}

/// Outcome returned by [`ToolSearcher::search`].
#[derive(Debug, Clone)]
pub struct SearchOutcome {
    /// Matched tools truncated to `limit`.
    pub hits: Vec<SearchHit>,
    /// Total matched count prior to truncation.
    pub total_matched: usize,
    /// Requested exact tool names that did not exist in the index.
    pub not_found: Vec<String>,
    /// Normalized group prefix that was applied, if any.
    pub resolved_group: Option<String>,
}

/// Pluggable search backend for `search_tools`.
pub trait ToolSearcher: Send + Sync {
    /// Searches the indexed tools and returns ranked hits.
    fn search(&self, query: &SearchQuery) -> SearchOutcome;
}
