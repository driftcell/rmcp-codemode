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
                "io.slow" => {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    Ok(json!({ "done": true }))
                }
                "ops.fail" => Err(ToolInvokeError {
                    kind: ExecutionErrorKind::ToolError,
                    message: "upstream boom".to_string(),
                }),
                "ops.nuke" => Ok(json!({ "nuked": true })),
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
        binding("math.add", &["tools", "math", "add"], Some(true), Some(false)),
        binding("io.slow", &["tools", "io", "slow"], Some(true), Some(false)),
        binding("ops.fail", &["tools", "ops", "fail"], Some(false), Some(false)),
        binding("ops.nuke", &["tools", "ops", "nuke"], Some(false), Some(true)),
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

        const [r1, r2] = await Promise.all([
            tools.math.add({ a: 10, b: 5 }),
            tools.math.add({ a: 20, b: 22 }),
        ]);
        return { first: r1.sum, second: r2.sum, total: r1.sum + r2.sum };
    "#;

    let out = exec.execute(code, &default_bindings(), Arc::new(MockInvoker), &cfg).await;

    assert!(out.ok, "unexpected failure: {:?}", out.error);
    assert_eq!(out.result, json!({ "first": 15, "second": 42, "total": 57 }));
    assert_eq!(out.tool_calls, 2);
    assert!(!out.logs_truncated);
    assert_eq!(out.logs.len(), 3);
    assert_eq!(out.logs[0].level, ConsoleLevel::Log);
    assert_eq!(out.logs[0].message, "starting 42");
    assert_eq!(out.logs[1].level, ConsoleLevel::Warn);
    assert!(out.logs[2].message.contains("[Circular]"));
}

#[tokio::test]
async fn enforces_max_steps_and_preserves_prior_logs() {
    let exec = QuickJsExecutor::new();
    let cfg = ExecutionConfig::builder().timeout(Duration::from_secs(5)).max_steps(200).build();

    let code = r#"
        console.log("before infinite loop");
        while (true) {}
    "#;

    let out = exec.execute(code, &default_bindings(), Arc::new(MockInvoker), &cfg).await;

    assert!(!out.ok);
    assert_eq!(out.error.as_ref().map(|e| e.kind), Some(ExecutionErrorKind::StepLimit));
    assert_eq!(out.logs.len(), 1);
    assert_eq!(out.logs[0].message, "before infinite loop");
}

#[tokio::test]
async fn enforces_wall_clock_timeout_on_slow_async_tool() {
    let exec = QuickJsExecutor::new();
    let cfg = ExecutionConfig::builder().timeout(Duration::from_millis(120)).build();

    let code = r#"
        console.log("calling slow tool");
        await tools.io.slow();
        return { done: true };
    "#;

    let out = exec.execute(code, &default_bindings(), Arc::new(MockInvoker), &cfg).await;

    assert!(!out.ok);
    assert_eq!(out.error.as_ref().map(|e| e.kind), Some(ExecutionErrorKind::Timeout));
    assert_eq!(out.logs.len(), 1);
    assert_eq!(out.logs[0].message, "calling slow tool");
}

#[tokio::test]
async fn enforces_memory_limit_and_tool_call_limit() {
    let exec = QuickJsExecutor::new();

    // 1. Memory limit
    let mem_cfg = ExecutionConfig::builder().memory_limit(2 * 1024 * 1024).build();
    let out = exec
        .execute(
            r#"const big = []; for (let i = 0; i < 500000; i++) big.push("x".repeat(100)); return big.length;"#,
            &default_bindings(),
            Arc::new(MockInvoker),
            &mem_cfg,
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
        )
        .await;
    assert!(!out.ok);
    assert_eq!(out.error.as_ref().map(|e| e.kind), Some(ExecutionErrorKind::ToolCallLimit));
    assert_eq!(out.tool_calls, 2);
}

#[tokio::test]
async fn enforces_read_only_only_and_deny_destructive_policies() {
    let exec = QuickJsExecutor::new();

    // read_only_only blocks ops.fail (read_only_hint = false) but allows math.add (read_only_hint = true).
    let ro_cfg = ExecutionConfig::builder().read_only_only(true).build();
    let ok_out = exec
        .execute(
            r#"return await tools.math.add({ a: 3, b: 4 });"#,
            &default_bindings(),
            Arc::new(MockInvoker),
            &ro_cfg,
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
        )
        .await;
    assert!(!denied_out.ok);
    assert_eq!(denied_out.error.as_ref().map(|e| e.kind), Some(ExecutionErrorKind::PolicyDenied));

    // deny_destructive blocks ops.nuke (destructive_hint = true).
    let no_nuke_cfg = ExecutionConfig::builder().deny_destructive(true).build();
    let nuke_out = exec
        .execute(
            r#"return await tools.ops.nuke();"#,
            &default_bindings(),
            Arc::new(MockInvoker),
            &no_nuke_cfg,
        )
        .await;
    assert!(!nuke_out.ok);
    assert_eq!(nuke_out.error.as_ref().map(|e| e.kind), Some(ExecutionErrorKind::PolicyDenied));
}

#[tokio::test]
async fn tool_errors_are_catchable_in_js_and_host_hooks_stay_private() {
    let exec = QuickJsExecutor::new();
    let cfg = ExecutionConfig::default();

    let code = r#"
        let caught = null;
        try {
            await tools.ops.fail();
        } catch (e) {
            caught = e.message;
        }
        return {
            caught,
            hasEmitLog: typeof globalThis.__emitLog !== "undefined",
            hasInvokeTool: typeof globalThis.__invokeTool !== "undefined",
        };
    "#;

    let out = exec.execute(code, &default_bindings(), Arc::new(MockInvoker), &cfg).await;
    assert!(out.ok, "unexpected error: {:?}", out.error);
    assert_eq!(out.result["caught"], json!("upstream boom"));
    assert_eq!(out.result["hasEmitLog"], json!(false));
    assert_eq!(out.result["hasInvokeTool"], json!(false));
}
