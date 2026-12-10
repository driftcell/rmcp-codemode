use std::collections::HashMap;
use std::sync::Arc;

use oxc_allocator::Allocator;
use oxc_parser::Parser;
use oxc_span::SourceType;
use rmcp::handler::server::tool::{schema_for_output, schema_for_type};
use rmcp::model::{JsonObject, Tool, ToolAnnotations};
use rmcp_codemode::{
    CodeMode, CodeModeConfig, CodeModeError, Exposure, NamespaceStrategy, TsGenOptions,
    ValidationError, generate_dts, sanitize_identifier,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Shared pagination parameters reused across multiple tools.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct Pagination {
    /// 1-based page index.
    page: u32,
    /// Items per page (max 100).
    per_page: u32,
}

/// Pull request state filter.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum PrState {
    Open,
    Closed,
    All,
}

/// Input parameters for creating a pull request.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct CreatePrRequest {
    /// Repository in "owner/repo" format.
    repo: String,
    /// Pull request title.
    title: String,
    /// Optional labels applied to the PR.
    labels: Option<Vec<String>>,
    /// Arbitrary metadata tags.
    metadata: Option<HashMap<String, String>>,
}

/// Created pull request response.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct CreatePrResponse {
    /// Assigned pull request number.
    number: u64,
    /// Canonical web URL.
    url: String,
}

/// Input parameters for listing pull requests.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct ListPrRequest {
    /// Repository in "owner/repo" format.
    repo: String,
    /// Filter by PR state.
    state: Option<PrState>,
    /// Pagination controls.
    pagination: Option<Pagination>,
}

/// Input parameters for listing issues (reuses identical `Pagination` schema).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct ListIssuesRequest {
    /// Repository in "owner/repo" format.
    repo: String,
    /// Pagination controls.
    pagination: Option<Pagination>,
}

/// Input for sending an email.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct SendEmailRequest {
    /// Recipient email address.
    to: String,
    /// Email subject line.
    subject: String,
    /// Plain-text body.
    body: String,
}

fn assert_valid_typescript_dts(dts: &str) {
    let allocator = Allocator::default();
    let ret = Parser::new(&allocator, dts, SourceType::d_ts()).parse();
    assert!(
        ret.diagnostics.is_empty(),
        "Generated .d.ts failed TypeScript syntax parsing:\nErrors: {:?}\n\n--- Generated .d.ts ---\n{}",
        ret.diagnostics,
        dts
    );
}

fn make_tool<In: JsonSchema + 'static, Out: JsonSchema + 'static>(
    name: &str,
    desc: &str,
    annotations: Option<ToolAnnotations>,
) -> Tool {
    let mut t = Tool::new(name.to_string(), desc.to_string(), schema_for_type::<In>())
        .with_raw_output_schema(schema_for_output::<Out>());
    if let Some(a) = annotations {
        t = t.annotate(a);
    }
    t
}

#[test]
fn generates_valid_nested_namespaces_comments_annotations_and_deduplicates_defs() {
    let mut ro_ann = ToolAnnotations::new();
    ro_ann.read_only_hint = Some(true);
    ro_ann.idempotent_hint = Some(true);
    ro_ann.open_world_hint = Some(true);

    let mut write_ann = ToolAnnotations::new();
    write_ann.read_only_hint = Some(false);
    write_ann.destructive_hint = Some(false);

    let t_create_pr = make_tool::<CreatePrRequest, CreatePrResponse>(
        "github.create_pr",
        "Create a new pull request on GitHub.",
        Some(write_ann),
    );
    let t_list_pr =
        Tool::new("github.list_pr", "List pull requests.", schema_for_type::<ListPrRequest>())
            .annotate(ro_ann.clone());
    let t_list_issues = Tool::new(
        "github.list_issues",
        "List repository issues.",
        schema_for_type::<ListIssuesRequest>(),
    )
    .annotate(ro_ann);
    let t_send_email = Tool::new(
        "gmail.send_email",
        "Send an email via Gmail.",
        schema_for_type::<SendEmailRequest>(),
    );

    let tools = vec![&t_create_pr, &t_list_pr, &t_list_issues, &t_send_email];
    let dts = generate_dts(
        &tools,
        &TsGenOptions {
            root_namespace: "tools".to_string(),
            namespace_strategy: NamespaceStrategy::delimiter("."),
        },
    );

    assert_valid_typescript_dts(&dts);

    // Check namespace hierarchy.
    assert!(dts.contains("declare namespace tools {"));
    assert!(dts.contains("namespace github {"));
    assert!(dts.contains("namespace gmail {"));
    assert!(
        dts.contains("export function create_pr(input: CreatePrInput): Promise<CreatePrResponse>")
            || dts.contains(
                "export function create_pr(input: CreatePrInput): Promise<CreatePrOutput>"
            )
    );
    assert!(dts.contains("export function send_email(input: SendEmailInput): Promise<unknown>;"));

    // Rust doc comments preserved in JSDoc.
    assert!(dts.contains("Repository in \"owner/repo\" format."));
    assert!(dts.contains("Assigned pull request number."));
    assert!(dts.contains("@annotations readOnly=true, idempotent=true, openWorld=true"));

    // Structural deduplication: `Pagination` shared by `list_pr` and `list_issues` must appear ONCE.
    assert_eq!(
        dts.matches("export interface Pagination {").count(),
        1,
        "Expected shared Pagination $def to be deduplicated:\n{dts}"
    );
}

#[test]
fn handles_flat_strategy_hyphens_digits_and_reserved_words() {
    let t1 =
        Tool::new("github-list-pr", "List PRs with hyphens.", schema_for_type::<ListPrRequest>());
    let t2 = Tool::new("delete", "Reserved keyword tool name.", Arc::new(JsonObject::new()));
    let t3 = Tool::new("2fa-verify", "Leading digit tool name.", Arc::new(JsonObject::new()));

    let dts = generate_dts(
        &[&t1, &t2, &t3],
        &TsGenOptions {
            root_namespace: "api".to_string(),
            namespace_strategy: NamespaceStrategy::flat(),
        },
    );

    assert_valid_typescript_dts(&dts);
    assert!(dts.contains("declare namespace api {"));
    assert!(
        dts.contains("export function github_list_pr(input: GithubListPrInput): Promise<unknown>;")
    );
    assert!(dts.contains("export function delete_(): Promise<unknown>;"));
    assert!(dts.contains("export function _2fa_verify(): Promise<unknown>;"));

    // Prototype-pollution sensitive identifiers must be escaped.
    assert_eq!(sanitize_identifier("__proto__"), "__proto___");
    assert_eq!(sanitize_identifier("constructor"), "constructor_");
    assert_eq!(sanitize_identifier("prototype"), "prototype_");
}

#[test]
fn avoids_ts2411_on_additional_properties_and_preserves_serde_flatten_properties() {
    // 1. Object with both `properties` and `additionalProperties` -> intersection type, not interface.
    let mut addl_schema = JsonObject::new();
    addl_schema.insert("type".into(), json!("object"));
    addl_schema.insert(
        "properties".into(),
        json!({
            "count": { "type": "integer" },
            "label": { "type": "string" }
        }),
    );
    addl_schema.insert("required".into(), json!(["count"]));
    addl_schema.insert("additionalProperties".into(), json!({ "type": "string" }));
    let t_addl = Tool::new("kv.put", "Store structured + extra fields", Arc::new(addl_schema));

    // 2. `#[serde(flatten)]` schema: sibling `properties` alongside `oneOf` / `allOf`.
    let mut flatten_schema = JsonObject::new();
    flatten_schema.insert("type".into(), json!("object"));
    flatten_schema.insert(
        "properties".into(),
        json!({
            "request_id": { "type": "string" }
        }),
    );
    flatten_schema.insert("required".into(), json!(["request_id"]));
    flatten_schema.insert(
        "oneOf".into(),
        json!([
            {
                "type": "object",
                "properties": { "kind": { "const": "a" }, "a_val": { "type": "number" } },
                "required": ["kind", "a_val"]
            },
            {
                "type": "object",
                "properties": { "kind": { "const": "b" }, "b_val": { "type": "boolean" } },
                "required": ["kind", "b_val"]
            }
        ]),
    );
    let t_flatten = Tool::new("events.emit", "Emit flattened event", Arc::new(flatten_schema));

    let dts = generate_dts(&[&t_addl, &t_flatten], &TsGenOptions::default());
    assert_valid_typescript_dts(&dts);

    assert!(
        dts.contains(
            "export type PutInput = { count: number; label?: string } & Record<string, string>;"
        ),
        "expected intersection type avoiding TS2411:\n{dts}"
    );
    assert!(
        dts.contains("request_id: string")
            && dts.contains("a_val: number")
            && dts.contains("b_val: boolean"),
        "expected sibling properties preserved alongside oneOf:\n{dts}"
    );
}

#[derive(Clone)]
struct DummyHandler;
impl rmcp::ServerHandler for DummyHandler {}

#[test]
fn validation_catches_collisions_dangling_refs_and_unreachable_exposure() {
    let t_hyphen = Tool::new("github.list-pr", "Hyphen version", Arc::new(JsonObject::new()));
    let t_under = Tool::new("github.list_pr", "Underscore version", Arc::new(JsonObject::new()));
    let t_prefix = Tool::new("github", "Conflicts with github.*", Arc::new(JsonObject::new()));

    let mut bad_ref_schema = JsonObject::new();
    bad_ref_schema.insert("type".into(), json!("object"));
    bad_ref_schema
        .insert("properties".into(), json!({ "broken": { "$ref": "#/$defs/DoesNotExist" } }));
    let t_dangling = Tool::new("broken.tool", "Has dangling ref", Arc::new(bad_ref_schema));

    let t_unreachable =
        Tool::new("ghost.tool", "Searchable but uncallable", Arc::new(JsonObject::new()))
            .with_meta(rmcp_codemode::meta::exposure(Exposure {
                direct: false,
                search: true,
                code_mode: false,
            }));

    let cm = CodeMode::builder(DummyHandler)
        .config(CodeModeConfig::builder().namespace("class").build())
        .build();

    let err = cm
        .validate_tools(vec![t_hyphen, t_under, t_prefix, t_dangling, t_unreachable])
        .expect_err("expected validation errors");

    let CodeModeError::Validation(errors) = err else {
        panic!("expected CodeModeError::Validation, got {err:?}");
    };

    assert!(errors.iter().any(|e| matches!(e, ValidationError::InvalidRootNamespace { .. })));
    assert!(errors.iter().any(|e| matches!(e, ValidationError::IdentifierCollision { .. })));
    assert!(errors.iter().any(|e| matches!(e, ValidationError::NamespacePathCollision { .. })));
    assert!(errors.iter().any(|e| matches!(e, ValidationError::DanglingSchemaRef { .. })));
    assert!(errors.iter().any(|e| matches!(e, ValidationError::UnreachableSearchableTool { .. })));
}
