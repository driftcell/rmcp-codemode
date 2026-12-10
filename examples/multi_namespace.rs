//! Multi-namespace `rmcp-codemode` stdio MCP server example.
//!
//! Run with:
//! ```bash
//! cargo run --example multi_namespace
//! ```

use std::time::Duration;

use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::{Json, Parameters};
use rmcp::{ErrorData as McpError, ServerHandler, ServiceExt, tool, tool_handler, tool_router};
use rmcp_codemode::{CodeMode, ExecutionConfig, NamespaceStrategy};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Parameters for creating a pull request.
#[derive(Debug, Deserialize, JsonSchema)]
struct CreatePrRequest {
    /// Repository slug in `"owner/repo"` format.
    repo: String,
    /// Pull request title.
    title: String,
}

/// Created pull request details.
#[derive(Debug, Serialize, JsonSchema)]
struct CreatePrResponse {
    /// Assigned PR number.
    number: u64,
    /// Pull request title.
    title: String,
    /// Web URL of the created pull request.
    url: String,
}

/// Parameters for sending an email.
#[derive(Debug, Deserialize, JsonSchema)]
struct SendEmailRequest {
    /// Recipient email address.
    to: String,
    /// Email subject.
    subject: String,
    /// Email body text.
    body: String,
}

#[derive(Clone)]
struct WorkspaceServer {
    tool_router: ToolRouter<Self>,
}

#[tool_router]
impl WorkspaceServer {
    fn new() -> Self {
        Self { tool_router: Self::tool_router() }
    }

    #[tool(
        name = "github.pr.create",
        description = "Create a new pull request on GitHub.",
        annotations(read_only_hint = false, destructive_hint = false, open_world_hint = true)
    )]
    async fn create_pr(
        &self,
        Parameters(req): Parameters<CreatePrRequest>,
    ) -> Result<Json<CreatePrResponse>, McpError> {
        Ok(Json(CreatePrResponse {
            number: 101,
            title: req.title,
            url: format!("https://github.com/{}/pull/101", req.repo),
        }))
    }

    #[tool(
        name = "gmail.send_email",
        description = "Send an email via Gmail.",
        annotations(read_only_hint = false, destructive_hint = false, open_world_hint = true)
    )]
    async fn send_email(
        &self,
        Parameters(req): Parameters<SendEmailRequest>,
    ) -> Result<String, McpError> {
        Ok(format!(
            "Queued email to {} with subject '{}' ({} bytes)",
            req.to,
            req.subject,
            req.body.len()
        ))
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
impl ServerHandler for WorkspaceServer {}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let service = CodeMode::builder(WorkspaceServer::new())
        .namespace("tools")
        .namespace_strategy(NamespaceStrategy::delimiter("."))
        .execution(
            ExecutionConfig::builder()
                .timeout(Duration::from_secs(10))
                .max_steps(100_000)
                .memory_limit(64 * 1024 * 1024)
                .build(),
        )
        .build();

    let running = service.serve(rmcp::transport::stdio()).await?;
    running.waiting().await?;
    Ok(())
}
