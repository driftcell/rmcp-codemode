#![deny(missing_docs)]
#![deny(rustdoc::broken_intra_doc_links)]
#![deny(rustdoc::private_intra_doc_links)]
#![deny(rustdoc::bare_urls)]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![cfg_attr(feature = "search", doc = "[search module]: search/index.html")]
#![cfg_attr(
    not(feature = "search"),
    doc = "[search module]: https://docs.rs/rmcp-codemode/latest/rmcp_codemode/search/"
)]

//! Progressive tool discovery and resource-constrained JavaScript orchestration for
//! [`rmcp`](https://docs.rs/rmcp/3.13.0/rmcp/) MCP servers.
//!
//! `rmcp-codemode` wraps an existing
//! [`rmcp::ServerHandler`](https://docs.rs/rmcp/3.13.0/rmcp/handler/server/trait.ServerHandler.html)
//! without changing its tool implementations. Instead of sending every tool and JSON Schema to an agent up front,
//! [`CodeMode`] exposes a smaller discovery surface and generates TypeScript declarations
//! on demand. With the default features, an agent can:
//!
//! 1. call `search_tools` to find relevant tools by keyword, group, or exact name;
//! 2. request detailed TypeScript declarations for only those tools;
//! 3. call `execute_code` to combine multiple tool calls in one async JavaScript program.
//!
//! Tools that benefit from a conventional MCP interface can remain directly listed and
//! callable. The wrapper forwards prompts, resources, tasks, and other non-tool server
//! behavior to the inner server.
//!
//! # When to use it
//!
//! Code Mode is useful when a server has enough tools that full schemas create context
//! pressure, when agents commonly chain several calls, or when typed discovery would help
//! an agent choose the right operation. It is less useful for a tiny catalog, for clients
//! that cannot call the meta-tools, or when executing JavaScript inside the server process
//! is unacceptable.
//!
//! **Code Mode is not an authorization boundary.** Exposure controls which invocation
//! surfaces a tool appears on; the inner server remains responsible for authenticating and
//! authorizing every call. See [Security](#security).
//!
//! # Architecture
//!
//! ```text
//! MCP client
//!   │ tools/list, tools/call, initialize, ...
//!   ▼
//! CodeMode<S>
//!   ├─ search_tools ──▶ tool index ──▶ concise summary or detailed .d.ts
//!   ├─ execute_code ──▶ CodeExecutor ──▶ ToolInvoker ──▶ inner ServerHandler
//!   ├─ direct tool ────────────────────────────────────▶ inner ServerHandler
//!   └─ prompts, resources, tasks, notifications, ... ──▶ inner ServerHandler
//! ```
//!
//! The wrapper lazily compiles the inner server's tools into a [`Catalog`]. That catalog
//! resolves [`Exposure`], sanitizes JavaScript paths, builds code-mode bindings and search
//! data, and records validation problems. See [`handler`] for caching and lifecycle rules.
//!
//! # Installation
//!
//! The crate supports Rust **1.88** and later and uses edition 2024. A typical stdio server
//! using the quick-start example needs:
//!
//! ```toml
//! [dependencies]
//! rmcp = { version = "3.13", features = ["server", "macros", "transport-io"] }
//! rmcp-codemode = "0.2"
//! tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
//! ```
//!
//! Add `schemars` and `serde` when your tools use typed parameter derives. Choose the
//! `rmcp` transport features required by your application; `transport-io` is specific to
//! the stdio example below.
//!
//! ## Feature flags
//!
//! | Feature | Default | What it adds |
//! | --- | --- | --- |
//! | `quickjs` | Yes | The `QuickJsExecutor` sandbox, a default executor for `execute_code`, and `CodeMode::new`. |
//! | `search` | Yes | The `search` module, BM25F indexing, `ToolSearcher`, and the `search_tools` meta-tool. |
//! | `search-zh` | No | Jieba segmentation for Han text; implies `search`. See [Chinese search](#chinese-search). |
//! | `templates` | Yes | The `AskamaRenderer` and compile-time checked output templates. |
//!
//! Without `templates`, [`PlainTextRenderer`] is the default. Without `search`,
//! `execute_code` is the only visible meta-tool. Without `quickjs`, supply a custom
//! [`CodeExecutor`] with
//! [`CodeModeBuilder::executor`]; calling [`CodeModeBuilder::build`] without one panics.
//! Schema generation, exposure metadata, configuration, and plain-text rendering remain
//! available with `--no-default-features`.
//!
//! docs.rs builds this crate with **all features**, including `search-zh`. Feature badges
//! identify APIs that are unavailable in a smaller build. Chinese configuration fields are
//! always present so configurations can be shared across builds, but Jieba behavior requires
//! `search-zh`.
//!
//! # Quick start
//!
//! Keep the existing `#[tool_router]` and `#[tool_handler]` implementation, then wrap the
//! server before passing it to
//! [`rmcp::ServiceExt::serve`](https://docs.rs/rmcp/3.13.0/rmcp/service/trait.ServiceExt.html#method.serve):
//!
//! ```rust,no_run
//! use std::time::Duration;
//! use rmcp::handler::server::router::tool::ToolRouter;
//! use rmcp::{ServerHandler, ServiceExt, tool, tool_handler, tool_router};
//! use rmcp_codemode::{CodeMode, ExecutionConfig};
//!
//! #[derive(Clone)]
//! struct MyServer {
//!     tool_router: ToolRouter<Self>,
//! }
//!
//! #[tool_router]
//! impl MyServer {
//!     fn new() -> Self {
//!         Self { tool_router: Self::tool_router() }
//!     }
//!
//!     /// Searchable and callable as `tools.github.pr.list`, but not directly listed.
//!     #[tool(name = "github.pr.list", description = "List pull requests")]
//!     async fn list_prs(&self) -> String {
//!         r#"[{"number": 1, "title": "Initial PR"}]"#.into()
//!     }
//!
//!     /// Remains visible in `tools/list` and directly callable through MCP.
//!     #[tool(
//!         name = "system.health",
//!         description = "Check server health",
//!         meta = rmcp_codemode::meta::direct()
//!     )]
//!     async fn health(&self) -> String {
//!         "ok".into()
//!     }
//! }
//!
//! #[tool_handler]
//! impl ServerHandler for MyServer {}
//!
//! #[tokio::main]
//! async fn main() -> Result<(), Box<dyn std::error::Error>> {
//!     let server = CodeMode::builder(MyServer::new())
//!         .namespace("tools")
//!         .execution(
//!             ExecutionConfig::builder()
//!                 .timeout(Duration::from_secs(10))
//!                 .max_steps(10_000)
//!                 .build(),
//!         )
//!         .build();
//!
//!     let running = server.serve(rmcp::transport::stdio()).await?;
//!     running.waiting().await?;
//!     Ok(())
//! }
//! ```
//!
//! With default features, `tools/list` now contains `system.health`, `search_tools`, and
//! `execute_code`. `github.pr.list` remains discoverable through search and callable as
//! `tools.github.pr.list(...)` inside `execute_code`.
//!
//! An abridged `tools/list` response looks like:
//!
//! ```text
//! {
//!   "tools": [
//!     { "name": "system.health", ... },
//!     { "name": "search_tools", ... },
//!     { "name": "execute_code", ... }
//!   ]
//! }
//! ```
//!
//! Calling `system.health` through `tools/call` is forwarded to the inner server, so its response
//! remains the inner tool's normal MCP result. Calling the code-mode-only `github.pr.list`
//! directly instead returns a tool-level error that the agent can correct:
//!
//! ```json
//! {
//!   "content": [{
//!     "type": "text",
//!     "text": "Tool 'github.pr.list' is not directly exposed in `tools/list`. Discover its TypeScript signature with 'search_tools' and invoke it via `await tools.github.pr.list(args)` inside 'execute_code'."
//!   }],
//!   "isError": true
//! }
//! ```
//!
//! Fully hidden tools receive a generic unavailable-tool error without exposing a JavaScript
//! path. Internal-only tools receive execution guidance without a search recommendation, and
//! builds without `search` never refer callers to the unavailable `search_tools` meta-tool.
//! Unknown tool names are forwarded to the inner server, which retains control over its own
//! unknown-name behavior.
//!
//! For a larger multi-namespace server, see
//! [`examples/multi_namespace.rs`](https://github.com/driftcell/rmcp-codemode/blob/main/examples/multi_namespace.rs).
//!
//! # Controlling tool exposure
//!
//! [`Exposure`] has three orthogonal flags, subject to the constraint that a searchable tool must
//! also be callable somewhere. Its presets cover the common combinations:
//!
//! | Preset | `tools/list` and direct `tools/call` | `search_tools` | `execute_code` |
//! | --- | :---: | :---: | :---: |
//! | [`Exposure::CODE_MODE_ONLY`] (default) | No | Yes | Yes |
//! | [`Exposure::DIRECT`] | Yes | No | No |
//! | [`Exposure::ALL`] | Yes | Yes | Yes |
//! | [`Exposure::INTERNAL_CODE_ONLY`] | No | No | Yes |
//! | [`Exposure::HIDDEN`] | No | No | No |
//!
//! Use [`meta::direct`], [`meta::all`], or [`meta::exposure`] in an rmcp tool attribute, or
//! install name-based rules with [`CodeModeBuilder::override_exposure`] and
//! [`CodeModeBuilder::override_group`]. The precedence is:
//!
//! **last matching builder override → tool metadata → [`CodeModeConfig::default_exposure`].**
//!
//! Rules match original MCP names such as `github.pr.*`, not sanitized JavaScript paths.
//! Calling a known non-direct tool directly returns a tool-level error rather than terminating
//! the MCP session. When search or execution is available, the error explains that route; hidden
//! tools receive a generic unavailable response. Internal exposure metadata is removed from
//! direct tools before they are sent to the client.
//!
//! # Discovery and execution
//!
//! With `search`, a concise query returns names, JavaScript paths, descriptions, and—when using
//! the default Askama renderer—annotation hints:
//!
//! ```json
//! {
//!   "query": "pull request",
//!   "group": "github.*",
//!   "format": "concise",
//!   "limit": 10
//! }
//! ```
//!
//! Omit `query` to browse hierarchical groups and pass `group` to drill down. Small groups and
//! exact paths automatically expand to detailed declarations. Otherwise, set `format` to
//! `"detailed"` to receive generated TypeScript declarations. Use `tools` for exact lookup by MCP
//! name or JavaScript path. The complete query grammar, ranking behavior, and custom backend
//! contract are in the [`search` module][search module].
//!
//! `execute_code` accepts an async JavaScript function body. Top-level `await` is supported;
//! use `return` to produce a JSON result:
//!
//! ```javascript
//! const prs = await tools.github.pr.list({ state: "open" });
//! const summaries = await Promise.all(
//!   prs.map((pr) => tools.github.pr.get({ number: pr.number })),
//! );
//! console.log(`loaded ${summaries.length} pull requests`);
//! return { count: summaries.length, summaries };
//! ```
//!
//! The default executor provides resource limits, cancellation, tool-call policies,
//! `console.*` capture, and structured errors. See [`runtime`], [`ExecuteOutput`], and
//! [`ExecutionConfig`] for the execution contract and defaults.
//!
//! ## Chinese search
//!
//! Enable optional Jieba support when Han text should be segmented into words rather than
//! overlapping bigrams:
//!
//! ```toml
//! rmcp-codemode = { version = "0.2", features = ["search-zh"] }
//! ```
//!
//! ```rust
//! use rmcp_codemode::SearchConfig;
//!
//! let search = SearchConfig::builder()
//!     .zh_domain_words(["工作项", "流水线", "合并请求"])
//!     .zh_stop_words(["的", "了", "和"])
//!     .build();
//! # let _ = search;
//! ```
//!
//! Pass this configuration to [`CodeModeBuilder::search`]. Indexing uses Jieba search mode;
//! queries use precise segmentation. Without `search-zh`, the same fields are inert and Han
//! text uses the built-in bigram fallback. Custom domain-word dictionaries are cached by
//! normalized word set, with at most eight sets process-wide. Jieba embeds a dictionary, so
//! consider its binary-size and target-platform cost in minimal or WebAssembly builds.
//!
//! # Catalog lifecycle
//!
//! By default, [`CatalogScope::Global`] builds one catalog lazily and shares it across all
//! clones of a [`CodeMode`]. If the inner tool set changes, call
//! [`CodeMode::invalidate_catalog`]. Use [`CatalogScope::PerRequest`] for request-dependent
//! tools or [`CatalogScope::Keyed`] for a bounded tenant/session cache. Key extraction that
//! returns `None` bypasses that cache; keyed eviction is arbitrary rather than LRU.
//!
//! Catalog construction collects validation errors instead of rejecting the server at
//! startup. Call [`CodeMode::validate_tools`] or [`CodeMode::validate_with_context`] as an
//! explicit preflight when collisions, invalid roots, unreachable tools, or dangling schema
//! references should be fatal. See [`ValidationError`].
//!
//! # Configuration and extension points
//!
//! - [`CodeModeConfig`] controls namespaces, exposure, catalog scope, and meta-tool names.
//! - [`SearchConfig`] controls limits, ranking weights, stop words, and Chinese segmentation.
//! - [`ExecutionConfig`] controls time, memory, stack, steps, tool calls, logs, and policies.
//! - [`RenderConfig`] controls structured content, JSON formatting, and result truncation.
//! - Implement `ToolSearcher` with `search` to replace BM25F.
//! - Implement [`CodeExecutor`] to supply another runtime or enforce a different trust model.
//! - Implement [`OutputRenderer`] to customize agent-facing text.
//!
//! Custom components are installed through [`CodeModeBuilder`]. Their documentation describes
//! the responsibilities that the wrapper delegates to them; in particular, a custom executor
//! must enforce its own tool allowlist, policies, limits, cancellation, and output bounds.
//!
//! # Security
//!
//! The default QuickJS executor is a **resource-constrained, in-process sandbox**, not an
//! operating-system or container security boundary. It exposes no filesystem or network API
//! by default, and tools are the intended host bridge. Do not rely on it alone to isolate
//! mutually hostile tenants; use process or container isolation where that is required.
//!
//! [`ExecutionConfig::read_only_only`] and [`ExecutionConfig::deny_destructive`] are policy
//! guards based on tool annotations, not substitutes for authorization. Their effectiveness
//! depends on accurate annotations from the inner server. Exposure similarly controls
//! discoverability and invocation surfaces rather than permissions.
//!
//! [`RenderConfig::max_result_bytes`] limits rendered result JSON only. Optional structured
//! content is attached separately, and console output has its own budgets.
//!
//! # Troubleshooting
//!
//! - **Only `execute_code` is listed:** enable `search` to synthesize `search_tools`.
//! - **`CodeMode::new` is unavailable or `build` panics:** `quickjs` is disabled; use
//!   [`CodeMode::builder`] and install a custom executor.
//! - **A tool is missing from `tools/list`:** its default exposure is code-mode-only; use
//!   [`meta::direct`] or an exposure override to keep it direct.
//! - **Chinese search still uses bigrams:** enable `search-zh`; the configuration fields alone
//!   do not enable Jieba.
//! - **New tools do not appear:** invalidate the global catalog or choose a request/keyed scope.
//! - **Only declarations are needed:** use [`generate_dts`] directly; it does not require
//!   QuickJS, search, or templates.
//!
//! # API map
//!
//! | Module | Start here when you need to… |
//! | --- | --- |
//! | [`handler`] | Wrap a server, configure caching, or understand MCP forwarding. |
//! | [`config`] | Tune exposure, execution, search, rendering, and meta-tools. |
//! | [`catalog`] | Inspect compiled catalogs or run validation manually. |
//! | [`schema`] | Generate standalone TypeScript declarations. |
//! | [`runtime`] | Execute code or implement an executor/invoker. |
//! | [`render`] | Customize concise, detailed, and execution output. |
//! | [`meta`] | Attach or parse exposure metadata on rmcp tools. |
//! | [`error`] | Handle validation and execution error categories. |
//! | [`search` module][search module] (`search` feature) | Use BM25F directly or implement a search backend. |

#[cfg(feature = "search")]
pub(crate) mod browse;
pub mod catalog;
pub mod config;
pub mod error;
pub mod handler;
pub mod meta;
pub mod render;
pub mod runtime;
pub mod schema;
#[cfg(feature = "search")]
pub mod search;

pub use catalog::{Catalog, CatalogEntry, ValidationReport};
pub use config::{
    Bm25fWeights, CatalogKeyExtractor, CatalogScope, CodeModeConfig, CodeModeConfigBuilder,
    DEFAULT_STOP_WORDS, DEFAULT_ZH_STOP_WORDS, ExecutionConfig, ExecutionConfigBuilder, Exposure,
    ExposureRule, MetaToolsConfig, NamespaceStrategy, RenderConfig, RenderConfigBuilder,
    SearchConfig, SearchConfigBuilder, SearchFormat,
};
pub use error::{CodeModeError, ExecutionErrorKind, ValidationError};
pub use handler::{CodeMode, CodeModeBuilder};
#[cfg(feature = "templates")]
pub use render::AskamaRenderer;
pub use render::{
    BrowseSubgroupView, BrowseToolView, BrowseToolsView, ConciseToolView, OutputRenderer,
    PlainTextRenderer, SearchConciseView, SearchDetailedView,
};
#[cfg(feature = "quickjs")]
pub use runtime::QuickJsExecutor;
pub use runtime::preprocess::{preprocess_code, strip_markdown_fence};
pub use runtime::{
    CodeExecutor, ConsoleEntry, ConsoleLevel, ExecuteCodeParams, ExecuteError, ExecuteOutput,
    ToolBinding, ToolInvokeError, ToolInvoker,
};
pub use schema::{TsGenOptions, generate_dts, sanitize_identifier};
#[cfg(feature = "search")]
pub use search::{
    Bm25fSearcher, IndexedTool, SearchHit, SearchOutcome, SearchQuery, SearchToolsParams,
    Tokenizer, ToolSearcher,
};
