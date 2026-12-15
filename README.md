# `rmcp-codemode`

> [!WARNING]
> **This project is deprecated and will no longer be developed.**
> All Code Mode functionality is now available in [`driftcell/rmcp-router`](https://github.com/driftcell/rmcp-router), which is the recommended replacement for existing and new projects. Thank you to everyone who used, tested, and contributed to `rmcp-codemode`—we hope to see you over at `rmcp-router`!

Minimal-intrusion **Code Mode** middleware for [`rmcp`](https://crates.io/crates/rmcp) 3.x MCP servers.

**[Read the complete API and usage guide on docs.rs](https://docs.rs/rmcp-codemode)** for feature selection, exposure and caching, search, Chinese segmentation, execution, security, and extension traits.

Instead of flooding an LLM's context window with dozens or hundreds of full JSON Schemas in `tools/list`, wrap your existing `rmcp::ServerHandler` in `CodeMode` to collapse your tool catalog into two progressive-disclosure meta-tools:

- **`search_tools`**: Hierarchical group browsing plus fielded **BM25F** keyword search, namespace/group glob filtering (`github.*`, `github.pr.*`), and exact tool lookup—returning compact summaries, grouped Markdown, or deduplicated TypeScript `.d.ts` declarations rendered with **Askama**.
- **`execute_code`**: Embedded **`rquickjs`** async sandbox where authorized tools are bound under a configurable namespace (`tools.<group>.<tool>`), with configurable wall-clock timeout, interrupt step budget, memory/stack caps, optional policy guards (`read_only_only`, `deny_destructive`), and `console.*` log capture.

## Architecture

![Architecture overview showing how CodeMode wraps an rmcp server with search_tools and execute_code.](https://raw.githubusercontent.com/driftcell/rmcp-codemode/main/docs/architecture.svg)

## Quick Start

Add `rmcp-codemode` to your `Cargo.toml`:

```toml
[dependencies]
rmcp = { version = "3.13", features = ["server", "macros", "transport-io"] }
rmcp-codemode = "0.2"
schemars = "1.2"
serde = { version = "1", features = ["derive"] }
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

Keep your existing `#[tool_router]` and `#[tool_handler]` untouched—just wrap your server with `CodeMode::new(...)` or `CodeMode::builder(...)`:

```rust
use std::time::Duration;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::{Json, Parameters};
use rmcp::{ErrorData as McpError, ServerHandler, ServiceExt, tool, tool_handler, tool_router};
use rmcp_codemode::{CodeMode, ExecutionConfig, NamespaceStrategy};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Deserialize, JsonSchema)]
struct CreatePrReq {
    /// Repository in "owner/repo" format.
    repo: String,
    /// Pull request title.
    title: String,
}

#[derive(Serialize, JsonSchema)]
struct CreatePrResp {
    /// Assigned PR number.
    number: u64,
    /// Pull request title.
    title: String,
    url: String,
}

#[derive(Clone)]
struct MyServer {
    tool_router: ToolRouter<Self>,
}

#[tool_router]
impl MyServer {
    fn new() -> Self {
        Self { tool_router: Self::tool_router() }
    }

    /// Default exposure is `CodeModeOnly`: hidden from `tools/list`,
    /// discoverable via `search_tools`, and callable as `tools.github.pr.create(...)`.
    #[tool(
        name = "github.pr.create",
        description = "Create a new GitHub pull request.",
        annotations(read_only_hint = false, destructive_hint = false, open_world_hint = true)
    )]
    async fn create_pr(&self, Parameters(req): Parameters<CreatePrReq>) -> Result<Json<CreatePrResp>, McpError> {
        Ok(Json(CreatePrResp {
            number: 42,
            title: req.title,
            url: format!("https://github.com/{}/pull/42", req.repo),
        }))
    }

    /// Opt-in direct exposure via `meta = rmcp_codemode::meta::direct()`.
    #[tool(
        name = "system.health",
        description = "Check server health.",
        annotations(read_only_hint = true, idempotent_hint = true, open_world_hint = false),
        meta = rmcp_codemode::meta::direct()
    )]
    async fn health(&self) -> Result<String, McpError> {
        Ok("ok".into())
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for MyServer {}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let server = CodeMode::builder(MyServer::new())
        .namespace("tools")
        .namespace_strategy(NamespaceStrategy::delimiter("."))
        .execution(
            ExecutionConfig::builder()
                .timeout(Duration::from_secs(10))
                .max_steps(100_000)
                .memory_limit(64 * 1024 * 1024)
                .max_tool_calls(50)
                .deny_destructive(false)
                .build(),
        )
        .build();

    let running = server.serve(rmcp::transport::stdio()).await?;
    running.waiting().await?;
    Ok(())
}
```

## Controlling Tool Exposure

Every tool has three orthogonal flags in `Exposure { direct, search, code_mode }`:

| Preset | `direct` | `search` | `code_mode` | Behavior |
| :--- | :---: | :---: | :---: | :--- |
| `Exposure::CODE_MODE_ONLY` (default) | `false` | `true` | `true` | Hidden from `tools/list`; direct `tools/call` rejected; discoverable & runnable in Code Mode |
| `Exposure::DIRECT` | `true` | `false` | `false` | Listed in `tools/list` and directly callable; excluded from Code Mode |
| `Exposure::ALL` | `true` | `true` | `true` | Listed & directly callable AND usable in Code Mode |
| `Exposure::INTERNAL_CODE_ONLY` | `false` | `false` | `true` | Unlisted and unsearchable, but callable inside `execute_code` |
| `Exposure::HIDDEN` | `false` | `false` | `false` | Disabled everywhere |

Configure per-tool via `#[tool(..., meta = rmcp_codemode::meta::direct())]` or in bulk via the Builder:

```rust
let server = CodeMode::builder(MyServer::new())
    .override_exposure("system.health", Exposure::DIRECT)
    .override_group("admin.*", Exposure::ALL)
    .build();
```

Internal `rmcp_codemode/exposure` metadata is stripped automatically before `tools/list` leaves the server.

## Progressive Discovery & Execution Flow

1. **Browse groups**:
   `search_tools({})` lists top-level groups; `search_tools({ group: "github" })` drills down. Small groups and exact paths automatically expand to full declarations.
2. **Search and inspect**:
   `search_tools({ query: "pull request review" })` returns ranked concise summaries. `search_tools({ tools: ["github.pr.create", "github.pr.list"], format: "detailed" })` returns deduplicated TypeScript `.d.ts` declarations with JSDoc comments and `@annotations`.
3. **Execute**:
   `execute_code({ code: "const pr = await tools.github.pr.create({ repo: 'acme/app', title: 'Hi' }); console.log('created', pr.number); return { pr };" })` runs in an isolated QuickJS runtime and returns the JSON result together with captured `console.*` logs.

### Operational semantics

- Keyword queries use OR matching with BM25F relevance ranking; there is no minimum-score threshold. A missing, empty, or whitespace-only `query` enters hierarchical browsing, while `tools: [...]` retains exact-lookup precedence. Browse limits are configured with `browse_inline_limit` (default 5) and `browse_max_entries` (default 20); group descriptions and L0 instruction injection are available through the corresponding `CodeMode` builder methods.
- The default `CatalogScope::Global` is a snapshot. Call `invalidate_catalog()` after dynamic tool changes, or use `PerRequest`/`Keyed` for dynamic or tenant-specific catalogs.
- Catalog validation is an explicit preflight step through `validate_tools`/`validate_with_context`; serving does not automatically reject collisions, dangling schema references, or invalid exposure combinations.
- `RenderConfig::max_result_bytes` limits only the result JSON rendered into text. Structured execute results intentionally contain the full `ExecuteOutput`, and console logs/errors have separate or no such budget.
- A custom `CodeExecutor` receives an unrestricted `ToolInvoker`; it must enforce the binding allowlist, policies, limits, cancellation, and output bounds itself.

## Feature Flags

| Feature | Default | Description |
| :--- | :---: | :--- |
| `quickjs` | Yes | Enables the built-in `rquickjs` (`QuickJsExecutor`) sandbox runtime |
| `search` | Yes | Enables the built-in fielded `Bm25fSearcher` and `search_tools` meta-tool |
| `search-zh` | No | Adds opt-in Jieba lexical segmentation for Han text; implies `search` |
| `templates` | Yes | Enables compile-time Askama templates (`AskamaRenderer`) for agent-friendly output |

All three subsystems are backed by public traits (`CodeExecutor`, `ToolSearcher`, `OutputRenderer`) so you can swap in custom implementations or use `rmcp_codemode::schema::generate_dts` standalone with `--no-default-features`.

With `search-zh`, Han runs use Jieba search-mode indexing and precise query segmentation; Kana/Hangul retain the bigram fallback. Chinese stop words live in `SearchConfig::zh_stop_words` (defaulting to `DEFAULT_ZH_STOP_WORDS`), independently of the general `stop_words`. Domain terms are configured directly:

```rust
let search = SearchConfig::builder()
    .zh_domain_words(["工作项", "流水线", "合并请求"])
    .build();
let server = CodeMode::builder(MyServer::new()).search(search).build();
```

`Tokenizer::from_config` provides the same configuration path for direct tokenizer users. `zh_stop_words` replaces the Chinese defaults when called explicitly. Custom Jieba instances are cached process-wide by normalized domain-word set with a bounded cache of eight sets, so per-request catalog rebuilds do not repeatedly materialize the same dictionary. These fields are inert without `search-zh`. In jieba-rs 0.12, custom dictionary materialization has different search-mode sub-gram behavior from the default static dictionary. The feature is native-oriented because the embedded dictionary uses `include-flate`/zstd.

## MSRV & License

- **Library MSRV**: Rust `1.88` (matching `rmcp` 3.x); development and test dependencies may require a newer toolchain.
- **License**: MIT, Copyright (c) 2026 Driftcell
