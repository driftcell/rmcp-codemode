use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use rmcp::model::ToolAnnotations;
use rmcp_codemode::{
    CodeExecutor, ConsoleLevel, ExecutionConfig, ExecutionErrorKind, QuickJsExecutor, ToolBinding,
    ToolInvokeError, ToolInvoker,
};
use serde_json::{Map, Value, json};
use tokio_util::sync::CancellationToken;

struct MockInvoker;

impl ToolInvoker for MockInvoker {
    fn invoke<'a>(
        &'a self,
        mcp_tool_name: &'a str,
        arguments: Option<Map<String, Value>>,
    ) -> Pin<Box<dyn Future<Output = Result<Value, ToolInvokeError>> + Send + 'a>> {
        let name = mcp_tool_name.to_string();
        Box::pin(async move {
            match name.as_str() {
                "math.add" => {
                    let args = arguments.unwrap_or_default();
                    let a = args.get("a").and_then(Value::as_i64).unwrap_or(0);
                    let b = args.get("b").and_then(Value::as_i64).unwrap_or(0);
                    Ok(json!({ "sum": a + b }))
                }
                "ops.ping" => {
                    // Verify zero-arg JS call sends `Some({})` rather than `None`.
                    Ok(json!({ "got_object": arguments.is_some() }))
                }
                "io.slow" => {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    Ok(json!({ "done": true }))
                }
                "ops.fail" => Err(ToolInvokeError {
                    kind: ExecutionErrorKind::ToolError,
                    message: "upstream boom".to_string(),
                }),
                "ops.nuke" => Ok(json!({ "nuked": true })),
                "ops.unannotated" => Ok(json!({ "ran": true })),
                _ => Err(ToolInvokeError {
                    kind: ExecutionErrorKind::ToolError,
                    message: format!("unknown mock tool {name}"),
                }),
            }
        })
    }
}

fn binding(
    mcp_name: &str,
    path: &[&str],
    read_only: Option<bool>,
    destructive: Option<bool>,
) -> ToolBinding {
    let mut ann = ToolAnnotations::new();
    ann.read_only_hint = read_only;
    ann.destructive_hint = destructive;
    ToolBinding {
        mcp_name: mcp_name.to_string(),
        path_segments: path.iter().map(|s| (*s).to_string()).collect(),
        annotations: Some(ann),
    }
}

fn default_bindings() -> Vec<ToolBinding> {
    vec![
        binding("math.add", &["tools", "math", "add"], Some(true), None),
        binding("ops.ping", &["tools", "ops", "ping"], Some(true), Some(false)),
        binding("io.slow", &["tools", "io", "slow"], Some(true), Some(false)),
        binding("ops.fail", &["tools", "ops", "fail"], Some(false), Some(false)),
        binding("ops.nuke", &["tools", "ops", "nuke"], Some(false), Some(true)),
        ToolBinding {
            mcp_name: "ops.unannotated".to_string(),
            path_segments: vec!["tools".into(), "ops".into(), "unannotated".into()],
            annotations: None,
        },
    ]
}

#[tokio::test]
async fn executes_async_tools_promise_all_and_captures_console_logs() {
    let exec = QuickJsExecutor::new();
    let cfg = ExecutionConfig::default();

    let code = r#"
        console.log("starting", 42);
        console.warn("careful");
        const circular = { name: "loop" };
        circular.self = circular;
        console.debug(circular);

        const [r1, r2, ping] = await Promise.all([
            tools.math.add({ a: 10, b: 5 }),
            tools.math.add({ a: 20, b: 22 }),
            tools.ops.ping(),
        ]);
        return {
            first: r1.sum,
            second: r2.sum,
            total: r1.sum + r2.sum,
            pingGotObject: ping.got_object,
        };
    "#;

    let out = exec
        .execute(code, &default_bindings(), Arc::new(MockInvoker), &cfg, CancellationToken::new())
        .await;

    assert!(out.ok, "unexpected failure: {:?}", out.error);
    assert_eq!(
        out.result,
        json!({ "first": 15, "second": 42, "total": 57, "pingGotObject": true })
    );
    assert_eq!(out.tool_calls, 3);
    assert!(!out.logs_truncated);
    assert_eq!(out.logs.len(), 3);
    assert_eq!(out.logs[0].level, ConsoleLevel::Log);
    assert_eq!(out.logs[0].message, "starting 42");
    assert_eq!(out.logs[1].level, ConsoleLevel::Warn);
    assert!(out.logs[2].message.contains("[Circular]"));
}

#[tokio::test]
async fn strips_markdown_fences_and_typescript_annotations() {
    let exec = QuickJsExecutor::new();
    let cfg = ExecutionConfig::default();

    let ts_code = r#"```ts
interface AddResult {
    sum: number;
}
type Pair = { a: number; b: number };
const pair: Pair = { a: 7, b: 8 };
const res = (await tools.math.add(pair)) as AddResult;
const double = (n: number): number => n * 2;
return { doubled: double(res!.sum) };
```"#;

    let out = exec
        .execute(
            ts_code,
            &default_bindings(),
            Arc::new(MockInvoker),
            &cfg,
            CancellationToken::new(),
        )
        .await;

    assert!(out.ok, "TypeScript script should succeed after stripping: {:?}", out.error);
    assert_eq!(out.result, json!({ "doubled": 30 }));
}

#[tokio::test]
async fn preserves_javascript_contextual_keywords_during_typescript_preprocessing() {
    let exec = QuickJsExecutor::new();
    let code = r#"
        const as = 40;
        let satisfies = 2;
        const identity = (type) => type;
        return { total: as + satisfies, identity: identity(1) };
    "#;

    let out = exec
        .execute(
            code,
            &default_bindings(),
            Arc::new(MockInvoker),
            &ExecutionConfig::default(),
            CancellationToken::new(),
        )
        .await;

    assert!(out.ok, "valid JavaScript should survive preprocessing: {:?}", out.error);
    assert_eq!(out.result, json!({ "total": 42, "identity": 1 }));
}

#[tokio::test]
async fn classifies_native_compile_syntax_error_from_exception_name() {
    let out = QuickJsExecutor::new()
        .execute(
            "const = 1;",
            &default_bindings(),
            Arc::new(MockInvoker),
            &ExecutionConfig::default(),
            CancellationToken::new(),
        )
        .await;

    assert!(!out.ok);
    let err = out.error.expect("error");
    assert_eq!(err.kind, ExecutionErrorKind::SyntaxError);
    assert!(err.message.contains("variable name expected"), "{err:?}");
}

#[tokio::test]
async fn runtime_messages_and_thrown_null_do_not_spoof_engine_error_kinds() {
    let exec = QuickJsExecutor::new();

    for message in
        ["unexpected token", "SyntaxError: fake", "expecting '}'", "interrupted", "out of memory"]
    {
        let code = format!("throw new Error({message:?});");
        let out = exec
            .execute(
                &code,
                &default_bindings(),
                Arc::new(MockInvoker),
                &ExecutionConfig::default(),
                CancellationToken::new(),
            )
            .await;

        assert!(!out.ok);
        assert_eq!(
            out.error.as_ref().map(|e| e.kind),
            Some(ExecutionErrorKind::RuntimeError),
            "message {message:?} was misclassified: {:?}",
            out.error
        );
    }

    let out = exec
        .execute(
            "throw null;",
            &default_bindings(),
            Arc::new(MockInvoker),
            &ExecutionConfig::default(),
            CancellationToken::new(),
        )
        .await;
    assert_eq!(out.error.as_ref().map(|e| e.kind), Some(ExecutionErrorKind::RuntimeError));
}

#[tokio::test]
async fn preserves_real_tool_error_kind() {
    let out = QuickJsExecutor::new()
        .execute(
            "await tools.ops.fail();",
            &default_bindings(),
            Arc::new(MockInvoker),
            &ExecutionConfig::default(),
            CancellationToken::new(),
        )
        .await;

    assert!(!out.ok);
    assert_eq!(out.error.as_ref().map(|e| e.kind), Some(ExecutionErrorKind::ToolError));
    assert!(out.error.unwrap().message.contains("upstream boom"));
}

#[tokio::test]
async fn does_not_match_runtime_errors_to_tool_errors_by_message() {
    let out = QuickJsExecutor::new()
        .execute(
            r#"
            try { await tools.ops.fail(); } catch (_) {}
            throw new Error("upstream boom");
            "#,
            &default_bindings(),
            Arc::new(MockInvoker),
            &ExecutionConfig::default(),
            CancellationToken::new(),
        )
        .await;

    assert!(!out.ok);
    assert_eq!(
        out.error.as_ref().map(|e| e.kind),
        Some(ExecutionErrorKind::RuntimeError),
        "actual error: {:?}",
        out.error
    );
}

#[tokio::test]
async fn rethrown_caught_tool_error_keeps_tool_error_kind() {
    let out = QuickJsExecutor::new()
        .execute(
            r#"
            let caught;
            try { await tools.ops.fail(); } catch (e) { caught = e; }
            throw caught;
            "#,
            &default_bindings(),
            Arc::new(MockInvoker),
            &ExecutionConfig::default(),
            CancellationToken::new(),
        )
        .await;

    assert_eq!(out.error.as_ref().map(|e| e.kind), Some(ExecutionErrorKind::ToolError));
}

#[tokio::test]
async fn enforces_max_steps_and_preserves_prior_logs() {
    let exec = QuickJsExecutor::new();
    let cfg = ExecutionConfig::builder().timeout(Duration::from_secs(5)).max_steps(200).build();

    let code = r#"
        console.log("before infinite loop");
        while (true) {}
    "#;

    let out = exec
        .execute(code, &default_bindings(), Arc::new(MockInvoker), &cfg, CancellationToken::new())
        .await;

    assert!(!out.ok);
    assert_eq!(out.error.as_ref().map(|e| e.kind), Some(ExecutionErrorKind::StepLimit));
    assert_eq!(out.logs.len(), 1);
    assert_eq!(out.logs[0].message, "before infinite loop");
}

#[tokio::test]
async fn enforces_wall_clock_timeout_and_cooperative_cancellation() {
    let exec = QuickJsExecutor::new();

    // 1. Timeout on slow async tool
    let cfg = ExecutionConfig::builder().timeout(Duration::from_millis(120)).build();
    let code = r#"
        console.log("calling slow tool");
        await tools.io.slow();
        return { done: true };
    "#;

    let out = exec
        .execute(code, &default_bindings(), Arc::new(MockInvoker), &cfg, CancellationToken::new())
        .await;

    assert!(!out.ok);
    assert_eq!(out.error.as_ref().map(|e| e.kind), Some(ExecutionErrorKind::Timeout));
    assert_eq!(out.logs.len(), 1);
    assert_eq!(out.logs[0].message, "calling slow tool");

    // 2. Cooperative cancellation via CancellationToken
    let cancel = CancellationToken::new();
    let cancel_trigger = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(60)).await;
        cancel_trigger.cancel();
    });

    let long_cfg = ExecutionConfig::builder().timeout(Duration::from_secs(5)).build();
    let out =
        exec.execute(code, &default_bindings(), Arc::new(MockInvoker), &long_cfg, cancel).await;

    assert!(!out.ok);
    assert_eq!(out.error.as_ref().map(|e| e.kind), Some(ExecutionErrorKind::Cancelled));
}

#[tokio::test]
async fn enforces_memory_limit_and_tool_call_limit() {
    let exec = QuickJsExecutor::new();

    // 1. Memory limit
    let mem_cfg = ExecutionConfig::builder().memory_limit(2 * 1024 * 1024).build();
    let out = exec
        .execute(
            r#"const buf = new Uint8Array(16 * 1024 * 1024); return buf.length;"#,
            &default_bindings(),
            Arc::new(MockInvoker),
            &mem_cfg,
            CancellationToken::new(),
        )
        .await;
    assert!(!out.ok);
    assert_eq!(
        out.error.as_ref().map(|e| e.kind),
        Some(ExecutionErrorKind::MemoryLimit),
        "actual error: {:?}",
        out.error
    );

    // 2. Tool call limit
    let call_cfg = ExecutionConfig::builder().max_tool_calls(2).build();
    let out = exec
        .execute(
            r#"
            await tools.math.add({ a: 1, b: 1 });
            await tools.math.add({ a: 2, b: 2 });
            await tools.math.add({ a: 3, b: 3 });
            return { ok: true };
            "#,
            &default_bindings(),
            Arc::new(MockInvoker),
            &call_cfg,
            CancellationToken::new(),
        )
        .await;
    assert!(!out.ok);
    assert_eq!(out.error.as_ref().map(|e| e.kind), Some(ExecutionErrorKind::ToolCallLimit));
    assert_eq!(out.tool_calls, 2);
}

#[tokio::test]
async fn enforces_read_only_only_and_fail_closed_deny_destructive_policies() {
    let exec = QuickJsExecutor::new();

    // read_only_only blocks ops.fail (read_only_hint = false) but allows math.add (read_only_hint = true).
    let ro_cfg = ExecutionConfig::builder().read_only_only(true).build();
    let ok_out = exec
        .execute(
            r#"return await tools.math.add({ a: 3, b: 4 });"#,
            &default_bindings(),
            Arc::new(MockInvoker),
            &ro_cfg,
            CancellationToken::new(),
        )
        .await;
    assert!(ok_out.ok);
    assert_eq!(ok_out.result, json!({ "sum": 7 }));

    let denied_out = exec
        .execute(
            r#"return await tools.ops.fail();"#,
            &default_bindings(),
            Arc::new(MockInvoker),
            &ro_cfg,
            CancellationToken::new(),
        )
        .await;
    assert!(!denied_out.ok);
    assert_eq!(denied_out.error.as_ref().map(|e| e.kind), Some(ExecutionErrorKind::PolicyDenied));

    // Fail-closed deny_destructive:
    // - blocks ops.nuke (destructive_hint = true)
    // - blocks ops.unannotated (annotations = None -> defaults destructive per MCP spec)
    // - allows math.add (read_only_hint = true, destructive_hint = None)
    let no_nuke_cfg = ExecutionConfig::builder().deny_destructive(true).build();
    let nuke_out = exec
        .execute(
            r#"return await tools.ops.nuke();"#,
            &default_bindings(),
            Arc::new(MockInvoker),
            &no_nuke_cfg,
            CancellationToken::new(),
        )
        .await;
    assert!(!nuke_out.ok);
    assert_eq!(nuke_out.error.as_ref().map(|e| e.kind), Some(ExecutionErrorKind::PolicyDenied));

    let unannotated_out = exec
        .execute(
            r#"return await tools.ops.unannotated();"#,
            &default_bindings(),
            Arc::new(MockInvoker),
            &no_nuke_cfg,
            CancellationToken::new(),
        )
        .await;
    assert!(!unannotated_out.ok);
    assert_eq!(
        unannotated_out.error.as_ref().map(|e| e.kind),
        Some(ExecutionErrorKind::PolicyDenied)
    );

    let ro_under_deny = exec
        .execute(
            r#"return await tools.math.add({ a: 1, b: 2 });"#,
            &default_bindings(),
            Arc::new(MockInvoker),
            &no_nuke_cfg,
            CancellationToken::new(),
        )
        .await;
    assert!(ro_under_deny.ok);
    assert_eq!(ro_under_deny.result, json!({ "sum": 3 }));
}

#[tokio::test]
async fn sandbox_hardening_frozen_namespaces_and_safe_return_serialization() {
    let exec = QuickJsExecutor::new();
    let cfg = ExecutionConfig::default();

    let code = r#"
        let caught = null;
        try {
            await tools.ops.fail();
        } catch (e) {
            caught = e.message;
        }
        const m = new Map([["k", 1]]);
        const s = new Set(["a", "b"]);
        const cyc = { x: 1 };
        cyc.self = cyc;
        return {
            caught,
            hasEmitLog: typeof globalThis.__emitLog !== "undefined",
            hasInvokeTool: typeof globalThis.__invokeTool !== "undefined",
            hasSharedArrayBuffer: typeof globalThis.SharedArrayBuffer !== "undefined",
            hasAtomics: typeof globalThis.Atomics !== "undefined",
            toolsFrozen: Object.isFrozen(tools) && Object.isFrozen(tools.math),
            toolsNullProto: Object.getPrototypeOf(tools) === null,
            mapVal: m,
            setVal: s,
            cycVal: cyc,
            errVal: new Error("sample"),
        };
    "#;

    let out = exec
        .execute(code, &default_bindings(), Arc::new(MockInvoker), &cfg, CancellationToken::new())
        .await;
    assert!(out.ok, "unexpected error: {:?}", out.error);
    assert_eq!(out.result["caught"], json!("upstream boom"));
    assert_eq!(out.result["hasEmitLog"], json!(false));
    assert_eq!(out.result["hasInvokeTool"], json!(false));
    assert_eq!(out.result["hasSharedArrayBuffer"], json!(false));
    assert_eq!(out.result["hasAtomics"], json!(false));
    assert_eq!(out.result["toolsFrozen"], json!(true));
    assert_eq!(out.result["toolsNullProto"], json!(true));
    assert_eq!(out.result["mapVal"], json!({ "k": 1 }));
    assert_eq!(out.result["setVal"], json!(["a", "b"]));
    assert_eq!(out.result["cycVal"]["self"], json!("[Circular]"));
    assert_eq!(out.result["errVal"]["message"], json!("sample"));
}
