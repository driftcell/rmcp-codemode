use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use oxc_allocator::Allocator;
use oxc_parser::Parser;
use oxc_span::SourceType;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::{Json, Parameters};
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ErrorData as McpError,
    JsonObject, ListToolsResult, PaginatedRequestParams, RequestId, ServerConfig, Tool,
};
use rmcp::service::{RequestContext, RoleServer};
use rmcp::{ServerHandler, ServiceExt, tool, tool_handler, tool_router};
use rmcp_codemode::{
    CatalogScope, CodeMode, ExecutionConfig, Exposure, RenderConfig, SearchConfig,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// Request to create a pull request.
#[derive(Debug, Deserialize, JsonSchema)]
struct CreatePrReq {
    /// Repository slug, e.g. "owner/repo".
    repo: String,
    /// Pull request title.
    title: String,
}

/// Created pull request record.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
struct PrRecord {
    /// Pull request number.
    number: u64,
    /// Repository slug.
    repo: String,
    /// Pull request title.
    title: String,
}

/// Request to list pull requests in a repository.
#[derive(Debug, Deserialize, JsonSchema)]
struct ListPrReq {
    /// Repository slug.
    repo: String,
}

/// List of pull requests.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct ListPrResp {
    /// Matching pull requests.
    items: Vec<PrRecord>,
}

/// Request to delete a branch permanently.
#[derive(Debug, Deserialize, JsonSchema)]
struct DeleteBranchReq {
    /// Branch name to delete.
    branch: String,
}

/// Request to send an email.
#[derive(Debug, Deserialize, JsonSchema)]
struct SendEmailReq {
    /// Recipient address.
    to: String,
    /// Email subject.
    subject: String,
}

#[derive(Clone)]
struct DemoServer {
    prs: Arc<Mutex<Vec<PrRecord>>>,
    tool_router: ToolRouter<Self>,
}

#[tool_router]
impl DemoServer {
    fn new() -> Self {
        Self { prs: Arc::new(Mutex::new(Vec::new())), tool_router: Self::tool_router() }
    }

    #[tool(
        name = "github.pr.create",
        description = "Create a new GitHub pull request.",
        annotations(read_only_hint = false, destructive_hint = false, open_world_hint = true)
    )]
    async fn create_pr(
        &self,
        Parameters(req): Parameters<CreatePrReq>,
    ) -> Result<Json<PrRecord>, McpError> {
        let mut guard = self.prs.lock().unwrap();
        let rec = PrRecord { number: (guard.len() + 1) as u64, repo: req.repo, title: req.title };
        guard.push(rec.clone());
        Ok(Json(rec))
    }

    #[tool(
        name = "github.pr.list",
        description = "List GitHub pull requests for a repository.",
        annotations(read_only_hint = true, idempotent_hint = true, open_world_hint = true)
    )]
    async fn list_prs(
        &self,
        Parameters(req): Parameters<ListPrReq>,
    ) -> Result<Json<ListPrResp>, McpError> {
        let guard = self.prs.lock().unwrap();
        let items = guard.iter().filter(|p| p.repo == req.repo).cloned().collect();
        Ok(Json(ListPrResp { items }))
    }

    #[tool(
        name = "github.branch.delete",
        description = "Permanently delete a GitHub branch.",
        annotations(read_only_hint = false, destructive_hint = true, open_world_hint = true)
    )]
    async fn delete_branch(
        &self,
        Parameters(req): Parameters<DeleteBranchReq>,
    ) -> Result<String, McpError> {
        Ok(format!("deleted {}", req.branch))
    }

    #[tool(
        name = "gmail.send_email",
        description = "Send an email via Gmail.",
        annotations(read_only_hint = false, destructive_hint = false, open_world_hint = true)
    )]
    async fn send_email(
        &self,
        Parameters(req): Parameters<SendEmailReq>,
    ) -> Result<String, McpError> {
        Ok(format!("sent to {} ({})", req.to, req.subject))
    }

    #[tool(
        name = "catalog.warehouse.list",
        description = "查看仓库列表",
        annotations(read_only_hint = true, idempotent_hint = true, open_world_hint = false)
    )]
    async fn warehouse_list(&self) -> Result<String, McpError> {
        Ok("warehouse".into())
    }

    #[tool(
        name = "system.health",
        description = "Check server health status.",
        annotations(read_only_hint = true, idempotent_hint = true, open_world_hint = false),
        meta = rmcp_codemode::meta::direct()
    )]
    async fn health(&self) -> Result<String, McpError> {
        Ok("healthy".to_string())
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for DemoServer {}

fn obj(val: Value) -> Option<Map<String, Value>> {
    val.as_object().cloned()
}

fn first_text(resp: &CallToolResult) -> String {
    resp.content.first().and_then(|c| c.as_text()).map(|t| t.text.clone()).unwrap_or_default()
}

fn is_error_response(resp: &CallToolResult) -> bool {
    resp.is_error == Some(true)
}

#[tokio::test]
async fn end_to_end_mcp_client_server_codemode_workflow() {
    let server = CodeMode::builder(DemoServer::new())
        .namespace("tools")
        .execution(
            ExecutionConfig::builder()
                .timeout(Duration::from_secs(5))
                .deny_destructive(true)
                .build(),
        )
        .render(RenderConfig::builder().max_result_bytes(512).build())
        .build();

    let (server_io, client_io) = tokio::io::duplex(64 * 1024);

    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("server serve");
        let _ = running.waiting().await;
    });

    let client = ().serve(client_io).await.expect("client connect");

    // 1. list_tools: only `system.health` (direct via meta) + `search_tools` + `execute_code`.
    let listed = client.list_tools(None).await.expect("list_tools");
    let tool_names: Vec<&str> = listed.tools.iter().map(|t| t.name.as_ref()).collect();
    assert_eq!(tool_names, vec!["system.health", "search_tools", "execute_code"]);

    // Internal `rmcp_codemode/exposure` metadata must be stripped on the wire.
    let health_tool = &listed.tools[0];
    assert!(health_tool.meta.is_none());

    // search_tools has a static description and read-only annotations.
    let search_tool = &listed.tools[1];
    let search_desc = search_tool.description.as_deref().unwrap_or_default();
    assert!(search_desc.contains("Omit query to browse"), "got: {search_desc}");
    assert!(!search_desc.contains("Available groups:"), "got: {search_desc}");
    assert_eq!(search_tool.annotations.as_ref().and_then(|a| a.read_only_hint), Some(true));

    // 2. Direct tool call to `system.health` succeeds.
    let health_resp = client
        .call_tool(CallToolRequestParams::new("system.health"))
        .await
        .expect("call system.health");
    assert_eq!(first_text(&health_resp), "healthy");

    // 3. Direct tool call to a CodeModeOnly tool returns a tool-level error (`is_error: Some(true)`)
    //    so the LLM receives the guidance instead of a protocol-level abort.
    let mut blocked_req = CallToolRequestParams::new("github.pr.list");
    blocked_req.arguments = obj(json!({ "repo": "acme/app" }));
    let blocked_resp =
        client.call_tool(blocked_req).await.expect("tool-level error should be Ok(CallToolResult)");
    assert!(is_error_response(&blocked_resp), "expected is_error=true for direct:false tool");
    let blocked_text = first_text(&blocked_resp);
    assert!(
        blocked_text.contains("execute_code") && blocked_text.contains("tools.github.pr.list"),
        "expected self-correction guidance, got: {blocked_text}"
    );

    // 4. A small group browsed without a query short-circuits to full declarations.
    let mut search_req = CallToolRequestParams::new("search_tools");
    search_req.arguments = obj(json!({ "group": "github.pr.*" }));
    let browse_resp = client.call_tool(search_req).await.expect("browse small group");
    let browse_text = first_text(&browse_resp);
    assert!(browse_text.contains("```ts"), "got:\n{browse_text}");
    assert!(browse_text.contains("namespace pr"), "got:\n{browse_text}");
    assert!(browse_text.contains("export function create"), "got:\n{browse_text}");
    assert!(browse_text.contains("export function list"), "got:\n{browse_text}");
    assert!(!browse_text.contains("gmail"));

    // 5. search_tools detailed mode returns valid TypeScript .d.ts wrapped in Askama template.
    let mut detail_req = CallToolRequestParams::new("search_tools");
    detail_req.arguments = obj(json!({
        "tools": ["github.pr.create", "github.pr.list"],
        "format": "detailed"
    }));
    let detail_resp = client.call_tool(detail_req).await.expect("search detailed");
    let detail_text = first_text(&detail_resp);
    let ts_block = detail_text
        .split("```ts\n")
        .nth(1)
        .and_then(|s| s.split("\n```").next())
        .expect("expected ```ts block in detailed search output");

    // Parse the returned .d.ts with oxc_parser to guarantee valid TypeScript!
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, ts_block, SourceType::d_ts()).parse();
    assert!(
        parsed.diagnostics.is_empty(),
        "returned .d.ts had syntax errors: {:?}\n{}",
        parsed.diagnostics,
        ts_block
    );
    assert!(
        ts_block.contains("export function create(input: CreateInput): Promise<CreateOutput>;")
    );
    assert!(ts_block.contains("export function list(input: ListInput): Promise<ListOutput>;"));
    assert!(ts_block.contains("@annotations readOnly=true, idempotent=true, openWorld=true"));

    // 6. execute_code runs multi-step async workflow (with TypeScript annotations) + console.log.
    let mut exec_req = CallToolRequestParams::new("execute_code");
    exec_req.arguments = obj(json!({
        "code": r#"
            console.log("creating PRs");
            const p1 = await tools.github.pr.create({ repo: "acme/app", title: "Feat: Code Mode" });
            const p2 = await tools.github.pr.create({ repo: "acme/app", title: "Fix: Docs" });
            const listed = await tools.github.pr.list({ repo: "acme/app" });
            console.info("total listed:", listed.items.length);
            return { created: [p1.number, p2.number], total: listed.items.length };
        "#
    }));
    let exec_resp = client.call_tool(exec_req).await.expect("execute_code");
    assert!(!is_error_response(&exec_resp));
    let exec_text = first_text(&exec_resp);
    assert!(exec_text.contains("## Execution Succeeded"), "got:\n{exec_text}");
    assert!(exec_text.contains("\"total\": 2"), "got:\n{exec_text}");
    assert!(exec_text.contains("[log] creating PRs"), "got:\n{exec_text}");
    assert!(exec_text.contains("[info] total listed: 2"), "got:\n{exec_text}");

    // 7. Oversized script return payload is truncated cleanly according to `max_result_bytes`.
    let mut big_req = CallToolRequestParams::new("execute_code");
    big_req.arguments = obj(json!({
        "code": r#"return { blob: "x".repeat(2000) };"#
    }));
    let big_resp = client.call_tool(big_req).await.expect("execute_code big");
    assert!(!is_error_response(&big_resp));
    let big_text = first_text(&big_resp);
    assert!(big_text.contains("[truncated:"), "expected truncation marker in:\n{big_text}");

    // 8. execute_code respects deny_destructive(true) and still returns logs emitted before denial.
    let mut deny_req = CallToolRequestParams::new("execute_code");
    deny_req.arguments = obj(json!({
        "code": r#"
            console.log("attempting destructive call");
            await tools.github.branch.delete_({ branch: "main" });
            return { deleted: true };
        "#
    }));
    let deny_resp = client.call_tool(deny_req).await.expect("execute_code denied");
    assert!(is_error_response(&deny_resp));
    let deny_text = first_text(&deny_resp);
    assert!(deny_text.contains("## Execution Failed"), "got:\n{deny_text}");
    assert!(deny_text.contains("policy_denied"), "got:\n{deny_text}");
    assert!(deny_text.contains("[log] attempting destructive call"), "got:\n{deny_text}");

    client.cancel().await.expect("client shutdown");
    let _ = server_task.await;
}

#[tokio::test]
async fn hierarchical_browse_modes_render_markdown_and_structured_content() {
    let server = CodeMode::builder(DemoServer::new())
        .browse_inline_limit(0)
        .browse_max_entries(2)
        .render(RenderConfig::builder().include_structured_search_result(true).build())
        .build();
    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("server serve");
        let _ = running.waiting().await;
    });
    let client = ().serve(client_io).await.expect("client connect");

    let root =
        client.call_tool(CallToolRequestParams::new("search_tools")).await.expect("root browse");
    let root_text = first_text(&root);
    assert!(root_text.contains("## Tool Groups (5 tools)"), "got:\n{root_text}");
    assert!(root_text.contains("### Subgroups"), "got:\n{root_text}");
    assert!(root_text.contains("Showing 2 of 3 entries"), "got:\n{root_text}");
    assert!(!root_text.contains("system.health"), "direct-only tool leaked:\n{root_text}");
    let structured = root.structured_content.as_ref().expect("structured browse");
    assert_eq!(structured["mode"], "browse");
    assert_eq!(structured["total_matched"], 5);
    assert_eq!(structured["truncated"], true);

    let mut nested_req = CallToolRequestParams::new("search_tools");
    nested_req.arguments = obj(json!({ "query": "  ", "group": "github.pr.*" }));
    let nested = client.call_tool(nested_req).await.expect("nested browse");
    let nested_text = first_text(&nested);
    assert!(nested_text.contains("## Group: `github.pr` (2 tools)"), "got:\n{nested_text}");
    assert!(nested_text.contains("`github.pr.create`"), "got:\n{nested_text}");
    assert!(!nested_text.contains("github.branch.delete"));

    let mut glob_req = CallToolRequestParams::new("search_tools");
    glob_req.arguments = obj(json!({ "group": "*.pr" }));
    let glob = client.call_tool(glob_req).await.expect("glob browse");
    let glob_text = first_text(&glob);
    assert!(glob_text.contains("tools.github.pr.create"), "got:\n{glob_text}");
    assert!(glob_text.contains("tools.github.pr.list"), "got:\n{glob_text}");
    assert!(!glob_text.contains("github.branch.delete"));

    let mut empty_req = CallToolRequestParams::new("search_tools");
    empty_req.arguments = obj(json!({ "group": "missing.*" }));
    let empty = client.call_tool(empty_req).await.expect("empty browse");
    assert!(!is_error_response(&empty));
    let empty_text = first_text(&empty);
    assert!(empty_text.contains("No visible tools exist under `missing`"), "got:\n{empty_text}");
    assert!(empty_text.contains("view top-level groups"), "got:\n{empty_text}");

    client.cancel().await.expect("client shutdown");
    let _ = server_task.await;
}

/// Custom server that paginates `list_tools` across 2 pages and toggles a dynamic tool
/// to verify both pagination following and `CatalogScope::PerRequest`.
#[derive(Clone)]
struct PaginatedDynamicServer {
    include_extra: Arc<AtomicBool>,
}

impl ServerHandler for PaginatedDynamicServer {
    async fn list_tools(
        &self,
        request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        let cursor = request.and_then(|p| p.cursor);
        match cursor.as_deref() {
            None => {
                let mut page = ListToolsResult::with_all_items(vec![Tool::new(
                    "page1.alpha",
                    "First page tool",
                    Arc::new(JsonObject::new()),
                )]);
                page.next_cursor = Some("page-2".to_string());
                Ok(page)
            }
            Some("page-2") => {
                let mut tools =
                    vec![Tool::new("page2.beta", "Second page tool", Arc::new(JsonObject::new()))];
                if self.include_extra.load(Ordering::Relaxed) {
                    tools.push(Tool::new(
                        "page2.gamma",
                        "Dynamic extra tool",
                        Arc::new(JsonObject::new()),
                    ));
                }
                Ok(ListToolsResult::with_all_items(tools))
            }
            Some(_) => Ok(ListToolsResult::with_all_items(vec![])),
        }
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        Ok(CallToolResult::success(vec![ContentBlock::text(format!(
            "{{\"called\":\"{}\"}}",
            request.name
        ))])
        .into())
    }
}

#[tokio::test]
async fn follows_list_tools_pagination_and_respects_per_request_scope() {
    let toggle = Arc::new(AtomicBool::new(false));
    let inner = PaginatedDynamicServer { include_extra: Arc::clone(&toggle) };

    let server = CodeMode::builder(inner).catalog_scope(CatalogScope::per_request()).build();

    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("server serve");
        let _ = running.waiting().await;
    });
    let client = ().serve(client_io).await.expect("client connect");

    // Initially page 1 + page 2 (without gamma) are both discovered and callable!
    let mut exec_req = CallToolRequestParams::new("execute_code");
    exec_req.arguments = obj(json!({
        "code": r#"
            const a = await tools.page1.alpha();
            const b = await tools.page2.beta();
            return { a: a.called, b: b.called };
        "#
    }));
    let resp = client.call_tool(exec_req).await.expect("execute paginated tools");
    assert!(!is_error_response(&resp));
    let txt = first_text(&resp);
    assert!(txt.contains("page1.alpha") && txt.contains("page2.beta"), "got:\n{txt}");

    // Flip dynamic flag: because CatalogScope::PerRequest is enabled, `page2.gamma` is
    // immediately visible on the next request without manual `invalidate_catalog()`.
    toggle.store(true, Ordering::Relaxed);
    let mut search_req = CallToolRequestParams::new("search_tools");
    search_req.arguments = obj(json!({ "group": "page2.*" }));
    let search_resp = client.call_tool(search_req).await.expect("search dynamic");
    let search_txt = first_text(&search_resp);
    assert!(
        search_txt.contains("export function gamma"),
        "expected dynamic tool in:\n{search_txt}"
    );

    client.cancel().await.expect("client shutdown");
    let _ = server_task.await;
}

#[test]
fn get_tool_filters_by_exposure_and_synthesizes_meta_tools() {
    let server = CodeMode::builder(DemoServer::new()).build();

    assert!(ServerHandler::get_tool(&server, "github.pr.list").is_none());
    assert!(ServerHandler::get_tool(&server, "gmail.send_email").is_none());

    let health = ServerHandler::get_tool(&server, "system.health").expect("direct tool");
    assert_eq!(health.name.as_ref(), "system.health");
    assert!(health.meta.is_none(), "internal exposure metadata must be stripped");

    let search = ServerHandler::get_tool(&server, "search_tools").expect("search_tools");
    assert_eq!(search.name.as_ref(), "search_tools");
    assert!(search.input_schema.contains_key("properties"));

    let execute = ServerHandler::get_tool(&server, "execute_code").expect("execute_code");
    assert_eq!(execute.name.as_ref(), "execute_code");
    assert!(execute.input_schema.contains_key("properties"));
}

#[test]
fn get_tool_respects_hidden_overrides_without_a_catalog() {
    let server = CodeMode::builder(DemoServer::new())
        .default_exposure(Exposure::DIRECT)
        .override_exposure("gmail.*", Exposure::HIDDEN)
        .build();

    assert!(ServerHandler::get_tool(&server, "github.pr.list").is_some());
    assert!(ServerHandler::get_tool(&server, "gmail.send_email").is_none());
}

#[test]
fn get_tool_filters_by_exposure_for_per_request_and_keyed_scopes() {
    let per_request =
        CodeMode::builder(DemoServer::new()).catalog_scope(CatalogScope::per_request()).build();
    let keyed = CodeMode::builder(DemoServer::new())
        .catalog_scope(CatalogScope::keyed(|_| Some("tenant-a".to_string()), 8))
        .build();

    for server in [&per_request, &keyed] {
        assert!(ServerHandler::get_tool(server, "github.pr.list").is_none());
        assert!(ServerHandler::get_tool(server, "system.health").is_some());
        assert!(ServerHandler::get_tool(server, "search_tools").is_some());
        assert!(ServerHandler::get_tool(server, "execute_code").is_some());
        let instructions = server.get_info().instructions.expect("instructions");
        assert!(!instructions.contains("Tool groups available"), "got:\n{instructions}");
        assert!(!instructions.contains("- `github`"), "got:\n{instructions}");
    }
}

#[tokio::test]
async fn get_tool_matches_built_global_catalog_set_and_schemas() {
    let server = CodeMode::builder(DemoServer::new()).build();
    let probe = server.clone();

    let pre_search = ServerHandler::get_tool(&probe, "search_tools").expect("pre-build search");
    let pre_execute = ServerHandler::get_tool(&probe, "execute_code").expect("pre-build execute");
    let cold_instructions = probe.get_info().instructions.expect("cold instructions");
    assert!(!cold_instructions.contains("Tool groups available"), "got:\n{cold_instructions}");
    assert!(ServerHandler::get_tool(&probe, "github.pr.list").is_none());

    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("server serve");
        let _ = running.waiting().await;
    });
    let client = ().serve(client_io).await.expect("client connect");

    let listed = client.list_tools(None).await.expect("list_tools");
    let listed_search =
        listed.tools.iter().find(|t| t.name.as_ref() == "search_tools").expect("search listed");
    let listed_execute =
        listed.tools.iter().find(|t| t.name.as_ref() == "execute_code").expect("execute listed");

    let post_search = ServerHandler::get_tool(&probe, "search_tools").expect("cached search");
    let post_execute = ServerHandler::get_tool(&probe, "execute_code").expect("cached execute");

    assert_eq!(pre_search.input_schema.as_ref(), post_search.input_schema.as_ref());
    assert_eq!(pre_search.input_schema.as_ref(), listed_search.input_schema.as_ref());
    assert_eq!(pre_search.description, post_search.description);
    assert_eq!(pre_search.description, listed_search.description);
    assert_eq!(pre_execute.input_schema.as_ref(), post_execute.input_schema.as_ref());
    assert_eq!(pre_execute.input_schema.as_ref(), listed_execute.input_schema.as_ref());
    let warm_instructions = probe.get_info().instructions.expect("warm instructions");
    assert!(warm_instructions.contains("Tool groups available"), "got:\n{warm_instructions}");
    assert!(warm_instructions.contains("- `github` (3 tools)"), "got:\n{warm_instructions}");

    assert!(ServerHandler::get_tool(&probe, "system.health").is_some());
    assert!(ServerHandler::get_tool(&probe, "github.pr.list").is_none());

    client.cancel().await.expect("client shutdown");
    let _ = server_task.await;
}

#[derive(Clone)]
struct CustomInitServer {
    called: Arc<AtomicBool>,
}

impl ServerHandler for CustomInitServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::default().with_instructions("Inner server instructions")
    }

    async fn initialize(
        &self,
        request: rmcp::model::InitializeRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<rmcp::model::InitializeResult, McpError> {
        self.called.store(true, Ordering::SeqCst);
        context.peer.set_peer_info(request.clone());
        self.negotiate_initialize(&request)
    }
}

#[test]
fn instructions_include_only_root_most_configured_groups_and_preserve_upstream() {
    let server = CodeMode::builder(CustomInitServer { called: Arc::new(AtomicBool::new(false)) })
        .group_description("github.pr", "Nested pull requests")
        .group_description("github.branch.rule", "Nested rules")
        .group_description("github.*", "GitHub operations")
        .group_description("gitlab.pr.*", "GitLab pull requests")
        .group_description("gitlab.branch.rule", "GitLab rules")
        .build();

    let first = server.get_info().instructions.expect("instructions");
    let second = server.get_info().instructions.expect("deterministic instructions");
    assert_eq!(first, second);
    assert!(first.starts_with("Inner server instructions\n\n"), "got:\n{first}");
    assert!(first.contains("Code Mode is enabled"), "got:\n{first}");
    assert!(first.contains("- `github`: GitHub operations"), "got:\n{first}");
    assert!(first.contains("- `gitlab.pr`: GitLab pull requests"), "got:\n{first}");
    assert!(first.contains("- `gitlab.branch.rule`: GitLab rules"), "got:\n{first}");
    assert!(!first.contains("- `github.pr`:"), "got:\n{first}");
    assert!(!first.contains("- `github.branch.rule`:"), "got:\n{first}");

    let disabled = CodeMode::builder(CustomInitServer { called: Arc::new(AtomicBool::new(false)) })
        .group_description("github", "GitHub operations")
        .inject_instructions(false)
        .build();
    let text = disabled.get_info().instructions.expect("instructions");
    assert!(text.contains("Inner server instructions"), "got:\n{text}");
    assert!(text.contains("Code Mode is enabled"), "got:\n{text}");
    assert!(!text.contains("Tool groups available"), "got:\n{text}");
}

#[test]
fn instructions_cap_configured_groups_at_twelve() {
    let server = CodeMode::builder(CustomInitServer { called: Arc::new(AtomicBool::new(false)) })
        .group_descriptions(
            (0..15).map(|index| (format!("group{index:02}.*"), format!("Description {index:02}"))),
        )
        .build();
    let text = server.get_info().instructions.expect("instructions");
    for index in 0..12 {
        assert!(text.contains(&format!("- `group{index:02}`")), "missing {index}:\n{text}");
    }
    assert!(!text.contains("- `group12`"), "got:\n{text}");
    assert!(text.contains("...and 3 more groups"), "got:\n{text}");
}

#[tokio::test]
async fn lifecycle_methods_preserve_inner_behavior_and_add_code_mode_info() {
    let called = Arc::new(AtomicBool::new(false));
    let server = CodeMode::builder(CustomInitServer { called: Arc::clone(&called) }).build();
    let probe = server.clone();
    let (peer_tx, peer_rx) = tokio::sync::oneshot::channel();

    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("server serve");
        peer_tx.send(running.peer().clone()).expect("send server peer");
        let _ = running.waiting().await;
    });
    let client = ().serve(client_io).await.expect("client connect");

    assert!(called.load(Ordering::SeqCst), "inner initialize override was skipped");
    let peer = client.peer().peer_info().expect("server peer info");
    let text = peer.instructions.as_deref().unwrap_or_default();
    assert!(text.contains("Inner server instructions"), "{text:?}");
    assert!(text.contains("Code Mode is enabled"), "{text:?}");
    assert!(peer.capabilities.tools.is_some());
    drop(peer);

    let context = RequestContext::<RoleServer>::new(
        RequestId::Number(1),
        peer_rx.await.expect("server peer"),
    );
    let discovered = probe.discover(context).await.expect("discover");
    let text = discovered.instructions.as_deref().unwrap_or_default();
    assert!(text.contains("Inner server instructions"), "{text:?}");
    assert!(text.contains("Code Mode is enabled"), "{text:?}");
    assert!(discovered.capabilities.tools.is_some());

    client.cancel().await.expect("client shutdown");
    let _ = server_task.await;
}

#[cfg(not(feature = "search"))]
#[test]
fn instructions_omit_search_tool_when_search_feature_is_disabled() {
    let server =
        CodeMode::builder(CustomInitServer { called: Arc::new(AtomicBool::new(false)) }).build();
    let text = server.get_info().instructions.unwrap_or_default();

    assert!(!text.contains("search_tools"), "{text:?}");
    assert!(text.contains("execute_code"), "{text:?}");
}

#[cfg(feature = "search-zh")]
#[tokio::test]
async fn search_zh_configuration_flows_through_code_mode_builder() {
    let server = CodeMode::builder(DemoServer::new())
        .search(SearchConfig::builder().zh_domain_words(["仓库列表"]).build())
        .build();

    let (server_io, client_io) = tokio::io::duplex(64 * 1024);
    let server_task = tokio::spawn(async move {
        let running = server.serve(server_io).await.expect("server serve");
        let _ = running.waiting().await;
    });
    let client = ().serve(client_io).await.expect("client connect");

    let mut search = CallToolRequestParams::new("search_tools");
    search.arguments = obj(json!({"query": "仓库列表"}));
    let response = client.call_tool(search).await.expect("search Chinese domain words");
    let text = first_text(&response);
    assert!(text.contains("tools.catalog.warehouse.list"), "{text}");

    client.cancel().await.expect("client shutdown");
    let _ = server_task.await;
}
