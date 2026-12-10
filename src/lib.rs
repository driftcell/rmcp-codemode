#![warn(missing_docs)]
#![cfg_attr(docsrs, feature(doc_cfg))]

//! # `rmcp-codemode`
//!
//! Minimal-intrusion **Code Mode** middleware for [`rmcp`] 3.x MCP servers.
//!
//! Wrap any [`rmcp::ServerHandler`] in [`CodeMode`] to collapse a large tool catalog into
//! two agent-friendly meta-tools:
//!
//! - `search_tools`: Fielded **BM25F** keyword search + group glob filtering (`github.*`,
//!   `github.pr.*`) + exact lookup, returning either `concise` summaries (default) or
//!   deduplicated TypeScript `.d.ts` declarations (`detailed`) rendered via **Askama**.
//! - `execute_code`: Embedded **`rquickjs`** async sandbox where authorized tools are exposed
//!   under a configurable namespace (default `tools.<group>.<fn>`), with configurable
//!   wall-clock timeout, step budget, memory/stack limits, cooperative cancellation,
//!   lightweight TypeScript syntax stripping, optional policy guards
//!   (`read_only_only`, `deny_destructive`), and `console.*` log capture.
//!
//! ## Quick Start
//!
//! ```rust,no_run
//! use std::time::Duration;
//! use rmcp::handler::server::router::tool::ToolRouter;
//! use rmcp::{ServerHandler, ServiceExt, tool, tool_handler, tool_router};
//! use rmcp_codemode::{CodeMode, ExecutionConfig, Exposure};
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
//!     /// Default: CodeModeOnly (hidden from list_tools, discoverable & runnable in Code Mode).
//!     #[tool(name = "github.pr.list", description = "List pull requests")]
//!     async fn list_prs(&self) -> String {
//!         r#"[{"number": 1, "title": "Initial PR"}]"#.into()
//!     }
//!
//!     /// Opt-in direct exposure via `meta = rmcp_codemode::meta::direct()`.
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
//! # async fn run() -> Result<(), Box<dyn std::error::Error>> {
//! let server = CodeMode::builder(MyServer::new())
//!     .namespace("tools")
//!     .execution(
//!         ExecutionConfig::builder()
//!             .timeout(Duration::from_secs(10))
//!             .max_steps(10_000)
//!             .build(),
//!     )
//!     .build();
//!
//! let _running = server.serve(rmcp::transport::stdio()).await?;
//! # Ok(())
//! # }
//! ```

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
    ConciseToolView, OutputRenderer, PlainTextRenderer, SearchConciseView, SearchDetailedView,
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
