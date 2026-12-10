//! Configuration types and ergonomic Builders for `rmcp-codemode`.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use rmcp::service::{RequestContext, RoleServer};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Orthogonal visibility and invocation controls for an MCP tool.
///
/// When a server is wrapped in [`crate::CodeMode`], tools default to
/// [`Exposure::CODE_MODE_ONLY`] so `tools/list` stays compact. Individual tools
/// or groups can override this via `Tool.meta` (see [`crate::meta`]) or via
/// [`crate::CodeModeBuilder`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exposure {
    /// If `true`, the tool is listed in MCP `tools/list` and directly callable via `tools/call`.
    /// If `false`, the tool is hidden from `tools/list` and direct `tools/call` is rejected.
    pub direct: bool,
    /// If `true`, the tool is indexed and discoverable via `search_tools`.
    pub search: bool,
    /// If `true`, the tool is bound and callable inside `execute_code`.
    pub code_mode: bool,
}

impl Exposure {
    /// Default for Code Mode: hidden from `tools/list`, discoverable via `search_tools`,
    /// and callable inside `execute_code`.
    pub const CODE_MODE_ONLY: Self = Self { direct: false, search: true, code_mode: true };

    /// Classic direct MCP tool: listed in `tools/list` and directly callable, excluded from Code Mode.
    pub const DIRECT: Self = Self { direct: true, search: false, code_mode: false };

    /// Exposed everywhere: directly listed/callable AND discoverable/callable in Code Mode.
    pub const ALL: Self = Self { direct: true, search: true, code_mode: true };

    /// Unlisted and unsearchable, but callable inside `execute_code` if the script knows its name.
    pub const INTERNAL_CODE_ONLY: Self = Self { direct: false, search: false, code_mode: true };

    /// Completely hidden and disabled across all surfaces.
    pub const HIDDEN: Self = Self { direct: false, search: false, code_mode: false };

    /// Returns a copy with [`Self::direct`] updated.
    #[must_use]
    pub const fn with_direct(mut self, direct: bool) -> Self {
        self.direct = direct;
        self
    }

    /// Returns a copy with [`Self::search`] updated.
    #[must_use]
    pub const fn with_search(mut self, search: bool) -> Self {
        self.search = search;
        self
    }

    /// Returns a copy with [`Self::code_mode`] updated.
    #[must_use]
    pub const fn with_code_mode(mut self, code_mode: bool) -> Self {
        self.code_mode = code_mode;
        self
    }

    /// Returns `true` if the combination is reachable (not `search=true` with both `direct=false` and `code_mode=false`).
    #[must_use]
    pub const fn is_valid(self) -> bool {
        !(self.search && !self.direct && !self.code_mode)
    }
}

impl Default for Exposure {
    fn default() -> Self {
        Self::CODE_MODE_ONLY
    }
}

/// Custom function type used by [`NamespaceStrategy::Custom`] to split raw tool names into segments.
pub type NamespaceSplitter = Arc<dyn Fn(&str) -> Vec<String> + Send + Sync>;

/// Custom function type used by [`CatalogScope::Keyed`] to extract a tenant/session cache key
/// from an incoming `RequestContext<RoleServer>`.
pub type CatalogKeyExtractor =
    Arc<dyn Fn(&RequestContext<RoleServer>) -> Option<String> + Send + Sync>;

/// Caching scope for the compiled tool [`crate::Catalog`].
///
/// For single-tenant stdio servers whose tool catalog is identical across all requests,
/// [`CatalogScope::Global`] (the default) builds the catalog once and reuses it.
/// For multi-tenant Streamable HTTP servers where `inner.list_tools()` filters tools per
/// caller (e.g. via `Authorization` or `Mcp-Session-Id` in `RequestContext::extensions`),
/// use [`CatalogScope::PerRequest`] or [`CatalogScope::Keyed`].
///
/// `ServerHandler::get_tool` is synchronous and has no request context. For
/// `PerRequest` and `Keyed`, it reports the context-free exposure policy—the
/// meta-tools plus tools whose resolved exposure is `direct`—rather than a
/// tenant's exact `list_tools` set.
#[derive(Clone, Default)]
pub enum CatalogScope {
    /// Single process-wide cached catalog shared across all requests (default).
    #[default]
    Global,
    /// Rebuild the catalog on every request without cross-request caching.
    PerRequest,
    /// Cache compiled catalogs keyed by an extractor closure (e.g. tenant or session ID).
    ///
    /// When `extractor` returns `None`, the catalog is built for that request without caching.
    /// `max_entries` bounds the in-memory cache size; zero is treated as one.
    Keyed {
        /// Closure extracting a cache key from the incoming `RequestContext`.
        extractor: CatalogKeyExtractor,
        /// Maximum number of distinct keys retained in memory.
        max_entries: usize,
    },
}

impl CatalogScope {
    /// Convenience constructor for [`CatalogScope::Global`].
    #[must_use]
    pub const fn global() -> Self {
        Self::Global
    }

    /// Convenience constructor for [`CatalogScope::PerRequest`].
    #[must_use]
    pub const fn per_request() -> Self {
        Self::PerRequest
    }

    /// Convenience constructor for [`CatalogScope::Keyed`].
    #[must_use]
    pub fn keyed<F>(extractor: F, max_entries: usize) -> Self
    where
        F: Fn(&RequestContext<RoleServer>) -> Option<String> + Send + Sync + 'static,
    {
        Self::Keyed { extractor: Arc::new(extractor), max_entries: max_entries.max(1) }
    }
}

impl fmt::Debug for CatalogScope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Global => f.write_str("Global"),
            Self::PerRequest => f.write_str("PerRequest"),
            Self::Keyed { max_entries, .. } => {
                f.debug_struct("Keyed").field("max_entries", max_entries).finish()
            }
        }
    }
}

/// Strategy for grouping MCP tool names into nested TypeScript/JavaScript namespaces.
#[derive(Clone)]
pub enum NamespaceStrategy {
    /// Split tool names on a delimiter (default `"."`) into nested namespaces.
    ///
    /// Example: `"github.pr.create"` becomes `tools.github.pr.create(...)`.
    Delimiter(String),

    /// Keep every tool flat under the root namespace without nested sub-namespaces.
    ///
    /// Example: `"github-list-pr"` becomes `tools.github_list_pr(...)`.
    Flat,

    /// Custom path splitter returning `[group_segments..., function_name]`.
    ///
    /// If the closure returns an empty `Vec`, the raw tool name is used as a single flat segment.
    Custom(NamespaceSplitter),
}

impl NamespaceStrategy {
    /// Convenience constructor for [`NamespaceStrategy::Delimiter`].
    #[must_use]
    pub fn delimiter(sep: impl Into<String>) -> Self {
        Self::Delimiter(sep.into())
    }

    /// Convenience constructor for [`NamespaceStrategy::Flat`].
    #[must_use]
    pub const fn flat() -> Self {
        Self::Flat
    }

    /// Convenience constructor for [`NamespaceStrategy::Custom`].
    #[must_use]
    pub fn custom<F>(f: F) -> Self
    where
        F: Fn(&str) -> Vec<String> + Send + Sync + 'static,
    {
        Self::Custom(Arc::new(f))
    }

    /// Splits a raw MCP tool name into raw path segments `[group..., fn_name]`.
    #[must_use]
    pub fn split(&self, raw_name: &str) -> Vec<String> {
        match self {
            Self::Delimiter(sep) if !sep.is_empty() => {
                let parts: Vec<String> = raw_name
                    .split(sep.as_str())
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string)
                    .collect();
                if parts.is_empty() { vec![raw_name.to_string()] } else { parts }
            }
            Self::Delimiter(_) | Self::Flat => vec![raw_name.to_string()],
            Self::Custom(f) => {
                let parts: Vec<String> =
                    f(raw_name).into_iter().filter(|s| !s.is_empty()).collect();
                if parts.is_empty() { vec![raw_name.to_string()] } else { parts }
            }
        }
    }
}

impl Default for NamespaceStrategy {
    fn default() -> Self {
        Self::Delimiter(".".to_string())
    }
}

impl fmt::Debug for NamespaceStrategy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Delimiter(sep) => f.debug_tuple("Delimiter").field(sep).finish(),
            Self::Flat => f.write_str("Flat"),
            Self::Custom(_) => f.write_str("Custom(<fn>)"),
        }
    }
}

/// Output verbosity for `search_tools`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SearchFormat {
    /// Return tool names, descriptions, and annotation hints only (default).
    #[default]
    Concise,
    /// Return deduplicated TypeScript `.d.ts` declarations for matched tools.
    Detailed,
}

/// Field weights and saturation parameters for BM25F tool search.
#[derive(Debug, Clone)]
pub struct Bm25fWeights {
    /// Weight for tool name, namespace segments, and `annotations.title`.
    pub name: f64,
    /// Weight for tool-level `description`.
    pub description: f64,
    /// Weight for input/output JSON Schema property names.
    pub schema_names: f64,
    /// Weight for input/output JSON Schema field descriptions and enum literals.
    pub schema_descriptions: f64,
    /// Length normalization parameter `b` for the `name` field.
    pub b_name: f64,
    /// Length normalization parameter `b` for the `description` field.
    pub b_description: f64,
    /// Length normalization parameter `b` for the `schema_names` field.
    pub b_schema_names: f64,
    /// Length normalization parameter `b` for the `schema_descriptions` field.
    pub b_schema_descriptions: f64,
    /// Term-frequency saturation parameter `k1`.
    pub k1: f64,
}

impl Default for Bm25fWeights {
    fn default() -> Self {
        Self {
            name: 3.0,
            description: 1.5,
            schema_names: 1.2,
            schema_descriptions: 0.8,
            b_name: 0.3,
            b_description: 0.6,
            b_schema_names: 0.4,
            b_schema_descriptions: 0.7,
            k1: 1.2,
        }
    }
}

/// Configuration for `search_tools` and BM25F indexing.
#[derive(Debug, Clone)]
pub struct SearchConfig {
    /// Default output format when the caller omits `format`.
    pub default_format: SearchFormat,
    /// Default maximum number of tools returned when `limit` is omitted.
    pub default_limit: usize,
    /// Hard upper bound on `limit`. Zero is treated as one, including direct field mutation.
    pub max_limit: usize,
    /// Whether to append top-level group counts to `search_tools`'s tool description.
    pub inject_group_hints: bool,
    /// BM25F field weights and parameters.
    pub weights: Bm25fWeights,
    /// General stop words removed during tokenization.
    pub stop_words: Vec<String>,
    /// Chinese function words removed from Jieba tokens. Used only with `search-zh`.
    pub zh_stop_words: Vec<String>,
    /// Han domain terms added to the Jieba dictionary. Used only with `search-zh`.
    /// Up to eight normalized domain-word sets are cached process-wide.
    pub zh_domain_words: Vec<String>,
}

/// Default minimal tool-domain stop words (preserves action verbs like `get`, `list`, `create`, `delete`).
pub const DEFAULT_STOP_WORDS: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "by", "for", "from", "has", "have", "in", "is",
    "it", "of", "on", "or", "that", "the", "this", "to", "was", "were", "will", "with",
];

/// Default Chinese function words used when `search-zh` is enabled. Action verbs are preserved.
pub const DEFAULT_ZH_STOP_WORDS: &[&str] = &[
    "的", "了", "和", "与", "或", "在", "中", "为", "对", "将", "把", "等", "及", "用于", "通过",
    "以及", "并且", "而", "也", "都", "就", "被", "从", "到",
];

impl Default for SearchConfig {
    fn default() -> Self {
        Self {
            default_format: SearchFormat::Concise,
            default_limit: 10,
            max_limit: 30,
            inject_group_hints: true,
            weights: Bm25fWeights::default(),
            stop_words: DEFAULT_STOP_WORDS.iter().map(|s| (*s).to_string()).collect(),
            zh_stop_words: DEFAULT_ZH_STOP_WORDS.iter().map(|s| (*s).to_string()).collect(),
            zh_domain_words: Vec::new(),
        }
    }
}

impl SearchConfig {
    /// Creates a new [`SearchConfigBuilder`].
    #[must_use]
    pub fn builder() -> SearchConfigBuilder {
        SearchConfigBuilder::default()
    }
}

/// Builder for [`SearchConfig`].
#[derive(Debug, Clone, Default)]
pub struct SearchConfigBuilder {
    inner: SearchConfig,
}

impl SearchConfigBuilder {
    /// Sets the default [`SearchFormat`] (`Concise` by default).
    #[must_use]
    pub fn default_format(mut self, format: SearchFormat) -> Self {
        self.inner.default_format = format;
        self
    }

    /// Sets the default result limit.
    #[must_use]
    pub fn default_limit(mut self, limit: usize) -> Self {
        self.inner.default_limit = limit.max(1);
        self
    }

    /// Sets the maximum allowed result limit.
    #[must_use]
    pub fn max_limit(mut self, limit: usize) -> Self {
        self.inner.max_limit = limit.max(1);
        self
    }

    /// Controls whether top-level group summaries are injected into `search_tools`'s description.
    #[must_use]
    pub fn inject_group_hints(mut self, enable: bool) -> Self {
        self.inner.inject_group_hints = enable;
        self
    }

    /// Replaces the BM25F field weights.
    #[must_use]
    pub fn weights(mut self, weights: Bm25fWeights) -> Self {
        self.inner.weights = weights;
        self
    }

    /// Replaces the stop-word list.
    #[must_use]
    pub fn stop_words<I, S>(mut self, words: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.inner.stop_words = words.into_iter().map(|s| s.into().to_lowercase()).collect();
        self
    }

    /// Replaces the Chinese stop-word list used with `search-zh`.
    #[must_use]
    pub fn zh_stop_words<I, S>(mut self, words: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.inner.zh_stop_words = words
            .into_iter()
            .map(Into::into)
            .map(|word: String| word.trim().to_string())
            .filter(|word| !word.is_empty())
            .collect();
        self
    }

    /// Replaces the Han domain terms added to Jieba with `search-zh`.
    #[must_use]
    pub fn zh_domain_words<I, S>(mut self, words: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.inner.zh_domain_words = {
            let mut normalized: Vec<String> = words
                .into_iter()
                .map(Into::into)
                .map(|word: String| word.trim().to_string())
                .filter(|word| !word.is_empty())
                .collect();
            normalized.dedup();
            normalized
        };
        self
    }

    /// Builds the [`SearchConfig`].
    #[must_use]
    pub fn build(mut self) -> SearchConfig {
        if self.inner.default_limit > self.inner.max_limit {
            self.inner.default_limit = self.inner.max_limit;
        }
        self.inner
    }
}

/// Configuration for sandboxed JavaScript execution in `execute_code`.
#[derive(Debug, Clone)]
pub struct ExecutionConfig {
    /// Maximum wall-clock duration for a single execution.
    pub timeout: Duration,
    /// Maximum QuickJS interrupt-handler callback ticks per execution.
    ///
    /// QuickJS invokes the interrupt handler periodically (roughly every 10,000 VM
    /// bytecode operations), so `10_000` ticks bounds pure-CPU loops cleanly while
    /// leaving ample headroom for normal orchestration scripts. Set to `0` to disable.
    pub max_steps: u64,
    /// Maximum QuickJS heap memory in bytes.
    pub memory_limit: usize,
    /// Maximum QuickJS call stack size in bytes.
    pub max_stack_size: usize,
    /// Maximum number of MCP tool calls allowed within one execution.
    pub max_tool_calls: usize,
    /// Maximum number of `console.*` entries captured.
    pub max_console_entries: usize,
    /// Maximum total UTF-8 bytes retained across all `console.*` entries.
    /// A truncation marker is appended after clipping and is not included in this budget.
    pub max_console_bytes: usize,
    /// Optional policy guard: if `true`, only tools with `read_only_hint == Some(true)` may be called.
    pub read_only_only: bool,
    /// Optional fail-closed policy guard: if `true`, blocks any tool that is NOT explicitly
    /// marked safe (`read_only_hint == Some(true)` or `destructive_hint == Some(false)`),
    /// matching the MCP specification default where `destructiveHint` defaults to `true`.
    pub deny_destructive: bool,
    /// Whether to strip common TypeScript type syntax (`: Type`, `as Type`, `satisfies Type`,
    /// `interface`, `type` aliases, and non-null `!`) before evaluating in QuickJS.
    /// Enabled by default (`true`) so LLM-generated TypeScript executes cleanly.
    /// One outer Markdown code fence is always removed, independently of this setting.
    pub strip_typescript: bool,
}

impl Default for ExecutionConfig {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(10),
            max_steps: 10_000,
            memory_limit: 64 * 1024 * 1024,
            max_stack_size: 1024 * 1024,
            max_tool_calls: 50,
            max_console_entries: 200,
            max_console_bytes: 32 * 1024,
            read_only_only: false,
            deny_destructive: false,
            strip_typescript: true,
        }
    }
}

impl ExecutionConfig {
    /// Creates a new [`ExecutionConfigBuilder`].
    #[must_use]
    pub fn builder() -> ExecutionConfigBuilder {
        ExecutionConfigBuilder::default()
    }
}

/// Builder for [`ExecutionConfig`].
#[derive(Debug, Clone, Default)]
pub struct ExecutionConfigBuilder {
    inner: ExecutionConfig,
}

impl ExecutionConfigBuilder {
    /// Sets the wall-clock execution timeout.
    #[must_use]
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.inner.timeout = timeout;
        self
    }

    /// Sets the maximum QuickJS interrupt-handler step ticks.
    #[must_use]
    pub fn max_steps(mut self, max_steps: u64) -> Self {
        self.inner.max_steps = max_steps;
        self
    }

    /// Sets the QuickJS heap memory limit in bytes.
    #[must_use]
    pub fn memory_limit(mut self, bytes: usize) -> Self {
        self.inner.memory_limit = bytes;
        self
    }

    /// Sets the QuickJS call stack limit in bytes.
    #[must_use]
    pub fn max_stack_size(mut self, bytes: usize) -> Self {
        self.inner.max_stack_size = bytes;
        self
    }

    /// Sets the maximum number of MCP tool calls allowed per script run.
    #[must_use]
    pub fn max_tool_calls(mut self, max_calls: usize) -> Self {
        self.inner.max_tool_calls = max_calls;
        self
    }

    /// Sets the maximum number of `console.*` log entries captured.
    #[must_use]
    pub fn max_console_entries(mut self, max_entries: usize) -> Self {
        self.inner.max_console_entries = max_entries;
        self
    }

    /// Sets the maximum total UTF-8 byte budget for captured `console.*` logs.
    #[must_use]
    pub fn max_console_bytes(mut self, max_bytes: usize) -> Self {
        self.inner.max_console_bytes = max_bytes;
        self
    }

    /// Enables or disables read-only sandbox mode (blocks tools without `read_only_hint == Some(true)`).
    #[must_use]
    pub fn read_only_only(mut self, enable: bool) -> Self {
        self.inner.read_only_only = enable;
        self
    }

    /// Enables or disables fail-closed destructive tool blocking.
    ///
    /// Per the MCP specification, `destructiveHint` defaults to `true` when omitted.
    /// When enabled, only tools explicitly marked `read_only_hint == Some(true)` or
    /// `destructive_hint == Some(false)` are permitted.
    #[must_use]
    pub fn deny_destructive(mut self, enable: bool) -> Self {
        self.inner.deny_destructive = enable;
        self
    }

    /// Enables or disables lightweight TypeScript syntax & Markdown fence stripping before QuickJS eval.
    #[must_use]
    pub fn strip_typescript(mut self, enable: bool) -> Self {
        self.inner.strip_typescript = enable;
        self
    }

    /// Builds the [`ExecutionConfig`].
    #[must_use]
    pub fn build(self) -> ExecutionConfig {
        self.inner
    }
}

/// Naming and description settings for the synthesized meta-tools.
#[derive(Debug, Clone)]
pub struct MetaToolsConfig {
    /// Tool name for discovery (default `"search_tools"`).
    pub search_tool_name: String,
    /// Tool name for sandboxed code execution (default `"execute_code"`).
    pub execute_tool_name: String,
    /// Optional custom description for `search_tools`.
    pub search_tool_description: Option<String>,
    /// Optional custom description for `execute_code`.
    pub execute_tool_description: Option<String>,
    /// Whether to append a concise Code Mode usage note to `ServerConfig::instructions`.
    pub append_server_instructions: bool,
}

impl Default for MetaToolsConfig {
    fn default() -> Self {
        Self {
            search_tool_name: "search_tools".to_string(),
            execute_tool_name: "execute_code".to_string(),
            search_tool_description: None,
            execute_tool_description: None,
            append_server_instructions: true,
        }
    }
}

/// Output rendering configuration for `search_tools` and `execute_code`.
#[derive(Debug, Clone)]
pub struct RenderConfig {
    /// Whether to attach the full `ExecuteOutput` as `CallToolResult::structured_content`.
    /// This is not truncated by `max_result_bytes`.
    pub include_structured_execute_result: bool,
    /// Whether to also populate `CallToolResult::structured_content` alongside rendered text for `search_tools`.
    pub include_structured_search_result: bool,
    /// Whether to pretty-print JSON result payloads inside the rendered execution output.
    pub pretty_json_result: bool,
    /// Maximum UTF-8 byte length of the serialized JSON return payload rendered into text output.
    ///
    /// Helps bound LLM context usage. Set to `0` for unlimited. The truncation marker is appended
    /// outside this budget. Structured content, console logs, and errors are not limited by it.
    /// Default is `64 KiB` (`65_536` bytes).
    pub max_result_bytes: usize,
}

impl Default for RenderConfig {
    fn default() -> Self {
        Self {
            include_structured_execute_result: false,
            include_structured_search_result: false,
            pretty_json_result: true,
            max_result_bytes: 64 * 1024,
        }
    }
}

impl RenderConfig {
    /// Creates a new [`RenderConfigBuilder`].
    #[must_use]
    pub fn builder() -> RenderConfigBuilder {
        RenderConfigBuilder::default()
    }
}

/// Builder for [`RenderConfig`].
#[derive(Debug, Clone, Default)]
pub struct RenderConfigBuilder {
    inner: RenderConfig,
}

impl RenderConfigBuilder {
    /// Controls whether `execute_code` also attaches `structured_content`.
    #[must_use]
    pub fn include_structured_execute_result(mut self, enable: bool) -> Self {
        self.inner.include_structured_execute_result = enable;
        self
    }

    /// Controls whether `search_tools` also attaches `structured_content`.
    #[must_use]
    pub fn include_structured_search_result(mut self, enable: bool) -> Self {
        self.inner.include_structured_search_result = enable;
        self
    }

    /// Controls whether JSON result payloads are pretty-printed in rendered output.
    #[must_use]
    pub fn pretty_json_result(mut self, enable: bool) -> Self {
        self.inner.pretty_json_result = enable;
        self
    }

    /// Sets the maximum UTF-8 byte budget for rendered JSON result payloads (`0` = unlimited).
    #[must_use]
    pub fn max_result_bytes(mut self, max_bytes: usize) -> Self {
        self.inner.max_result_bytes = max_bytes;
        self
    }

    /// Builds the [`RenderConfig`].
    #[must_use]
    pub fn build(self) -> RenderConfig {
        self.inner
    }
}

/// An exposure override rule matching either an exact tool name or a glob prefix (e.g. `"github.*"`).
#[derive(Debug, Clone)]
pub struct ExposureRule {
    /// Exact tool name or prefix glob such as `"github.*"` or `"github.pr.*"`.
    pub pattern: String,
    /// Exposure applied when the rule matches.
    pub exposure: Exposure,
}

impl ExposureRule {
    /// Checks whether this rule matches a tool name using the given namespace delimiter.
    #[must_use]
    pub fn matches(&self, tool_name: &str, delimiter: Option<&str>) -> bool {
        if self.pattern == "*" {
            return true;
        }
        if let Some(prefix) = self.pattern.strip_suffix(".*") {
            let sep = delimiter.unwrap_or(".");
            if tool_name == prefix {
                return true;
            }
            return tool_name.strip_prefix(prefix).is_some_and(|rest| rest.starts_with(sep));
        }
        if let Some(prefix) = self.pattern.strip_suffix('*') {
            return tool_name.starts_with(prefix);
        }
        tool_name == self.pattern
    }
}

/// Top-level configuration for [`crate::CodeMode`].
#[derive(Debug, Clone)]
pub struct CodeModeConfig {
    /// Root JS/TS namespace (default `"tools"`).
    pub namespace: String,
    /// Strategy for splitting tool names into nested namespaces.
    pub namespace_strategy: NamespaceStrategy,
    /// Default exposure for tools without a `Tool.meta` or builder override.
    pub default_exposure: Exposure,
    /// Ordered exposure overrides (later rules win).
    pub exposure_overrides: Vec<ExposureRule>,
    /// Caching scope for the compiled tool catalog (default [`CatalogScope::Global`]).
    pub catalog_scope: CatalogScope,
    /// Maximum pagination pages followed when collecting tools from `inner.list_tools()`.
    ///
    /// Prevents infinite loops against misbehaving upstream MCP servers. Default is `100`.
    pub max_list_pages: usize,
    /// Meta-tool naming and instructions configuration.
    pub meta_tools: MetaToolsConfig,
    /// BM25F search configuration.
    pub search: SearchConfig,
    /// Sandboxed JavaScript execution configuration.
    pub execution: ExecutionConfig,
    /// Output template rendering configuration.
    pub render: RenderConfig,
}

impl Default for CodeModeConfig {
    fn default() -> Self {
        Self {
            namespace: "tools".to_string(),
            namespace_strategy: NamespaceStrategy::default(),
            default_exposure: Exposure::CODE_MODE_ONLY,
            exposure_overrides: Vec::new(),
            catalog_scope: CatalogScope::Global,
            max_list_pages: 100,
            meta_tools: MetaToolsConfig::default(),
            search: SearchConfig::default(),
            execution: ExecutionConfig::default(),
            render: RenderConfig::default(),
        }
    }
}

impl CodeModeConfig {
    /// Creates a new [`CodeModeConfigBuilder`].
    #[must_use]
    pub fn builder() -> CodeModeConfigBuilder {
        CodeModeConfigBuilder::default()
    }

    /// Returns the delimiter string if [`NamespaceStrategy::Delimiter`] is configured.
    #[must_use]
    pub fn delimiter(&self) -> Option<&str> {
        match &self.namespace_strategy {
            NamespaceStrategy::Delimiter(s) if !s.is_empty() => Some(s.as_str()),
            _ => None,
        }
    }
}

/// Builder for [`CodeModeConfig`].
#[derive(Debug, Clone, Default)]
pub struct CodeModeConfigBuilder {
    inner: CodeModeConfig,
}

impl CodeModeConfigBuilder {
    /// Sets the root JS/TS namespace (default `"tools"`).
    #[must_use]
    pub fn namespace(mut self, namespace: impl Into<String>) -> Self {
        self.inner.namespace = namespace.into();
        self
    }

    /// Sets the [`NamespaceStrategy`].
    #[must_use]
    pub fn namespace_strategy(mut self, strategy: NamespaceStrategy) -> Self {
        self.inner.namespace_strategy = strategy;
        self
    }

    /// Sets the default [`Exposure`] for unannotated tools.
    #[must_use]
    pub fn default_exposure(mut self, exposure: Exposure) -> Self {
        self.inner.default_exposure = exposure;
        self
    }

    /// Adds an exposure override for an exact tool name or glob pattern (e.g. `"github.*"`).
    #[must_use]
    pub fn override_exposure(mut self, pattern: impl Into<String>, exposure: Exposure) -> Self {
        self.inner.exposure_overrides.push(ExposureRule { pattern: pattern.into(), exposure });
        self
    }

    /// Sets the [`CatalogScope`] controlling multi-tenant / per-request catalog caching.
    #[must_use]
    pub fn catalog_scope(mut self, scope: CatalogScope) -> Self {
        self.inner.catalog_scope = scope;
        self
    }

    /// Sets the maximum number of `list_tools` pagination pages followed during catalog compilation.
    #[must_use]
    pub fn max_list_pages(mut self, max_pages: usize) -> Self {
        self.inner.max_list_pages = max_pages.max(1);
        self
    }

    /// Sets the [`MetaToolsConfig`].
    #[must_use]
    pub fn meta_tools(mut self, meta_tools: MetaToolsConfig) -> Self {
        self.inner.meta_tools = meta_tools;
        self
    }

    /// Sets the [`SearchConfig`].
    #[must_use]
    pub fn search(mut self, search: SearchConfig) -> Self {
        self.inner.search = search;
        self
    }

    /// Sets the [`ExecutionConfig`].
    #[must_use]
    pub fn execution(mut self, execution: ExecutionConfig) -> Self {
        self.inner.execution = execution;
        self
    }

    /// Sets the [`RenderConfig`].
    #[must_use]
    pub fn render(mut self, render: RenderConfig) -> Self {
        self.inner.render = render;
        self
    }

    /// Builds the [`CodeModeConfig`].
    #[must_use]
    pub fn build(self) -> CodeModeConfig {
        self.inner
    }
}
