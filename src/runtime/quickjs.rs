//! Embedded `rquickjs` sandbox executor with async MCP tool bridge, timeout,
//! step budget, memory/stack limits, policy guards, and `console.*` capture.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use rquickjs::function::Async;
use rquickjs::{
    AsyncContext, AsyncRuntime, CatchResultExt, CaughtError, Ctx, Function, Promise,
    Value as JsValue,
};
use serde_json::{Map, Value};
use tokio::runtime::Handle;

use crate::config::ExecutionConfig;
use crate::error::ExecutionErrorKind;
use crate::runtime::console::ConsoleCollector;
use crate::runtime::{
    CodeExecutor, ConsoleLevel, ExecuteError, ExecuteOutput, ToolBinding, ToolInvoker,
};

/// Sandboxed JavaScript executor backed by `rquickjs` (`quickjs-ng`).
///
/// Each execution runs inside an isolated `tokio::task::spawn_blocking` thread with a fresh
/// `AsyncRuntime` and `AsyncContext` so synchronous JS infinite loops cannot starve Tokio
/// worker threads and no state leaks across invocations.
#[derive(Debug, Default, Clone, Copy)]
pub struct QuickJsExecutor;

impl QuickJsExecutor {
    /// Creates a new [`QuickJsExecutor`].
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl CodeExecutor for QuickJsExecutor {
    fn execute<'a>(
        &'a self,
        code: &'a str,
        bindings: &'a [ToolBinding],
        invoker: Arc<dyn ToolInvoker>,
        config: &'a ExecutionConfig,
    ) -> Pin<Box<dyn Future<Output = ExecuteOutput> + Send + 'a>> {
        let code = code.to_string();
        let bindings = bindings.to_vec();
        let config = config.clone();

        Box::pin(async move {
            let started = Instant::now();
            let outer_handle = Handle::current();
            let console =
                ConsoleCollector::new(config.max_console_entries, config.max_console_bytes);
            let tool_calls = Arc::new(AtomicUsize::new(0));
            let interrupt_reason: Arc<Mutex<Option<ExecutionErrorKind>>> =
                Arc::new(Mutex::new(None));
            let last_tool_error: Arc<Mutex<Option<(ExecutionErrorKind, String)>>> =
                Arc::new(Mutex::new(None));

            let console_clone = console.clone();
            let tool_calls_clone = Arc::clone(&tool_calls);
            let interrupt_clone = Arc::clone(&interrupt_reason);
            let last_err_clone = Arc::clone(&last_tool_error);
            let config_clone = config.clone();

            let blocking_fut = tokio::task::spawn_blocking(move || {
                let local_rt =
                    match tokio::runtime::Builder::new_current_thread().enable_time().build() {
                        Ok(rt) => rt,
                        Err(e) => {
                            return Err(ExecuteError {
                                kind: ExecutionErrorKind::Internal,
                                message: format!("failed to create local runtime: {e}"),
                                stack: None,
                            });
                        }
                    };

                local_rt.block_on(run_in_quickjs(
                    code,
                    bindings,
                    invoker,
                    outer_handle,
                    config_clone,
                    console_clone,
                    tool_calls_clone,
                    interrupt_clone,
                    last_err_clone,
                ))
            });

            // Outer wall-clock timeout guarantees cancellation even if JS is awaiting slow tool I/O.
            let outcome = match tokio::time::timeout(config.timeout, blocking_fut).await {
                Ok(Ok(res)) => res,
                Ok(Err(join_err)) => Err(ExecuteError {
                    kind: ExecutionErrorKind::Internal,
                    message: format!("sandbox task panicked or was cancelled: {join_err}"),
                    stack: None,
                }),
                Err(_) => Err(ExecuteError {
                    kind: ExecutionErrorKind::Timeout,
                    message: format!("execution timed out after {}ms", config.timeout.as_millis()),
                    stack: None,
                }),
            };

            let duration_ms = started.elapsed().as_millis() as u64;
            let (logs, logs_truncated) = console.snapshot();
            let calls_count = tool_calls.load(Ordering::Relaxed);

            match outcome {
                Ok(result) => ExecuteOutput {
                    ok: true,
                    result,
                    error: None,
                    logs,
                    logs_truncated,
                    duration_ms,
                    tool_calls: calls_count,
                },
                Err(error) => ExecuteOutput {
                    ok: false,
                    result: Value::Null,
                    error: Some(error),
                    logs,
                    logs_truncated,
                    duration_ms,
                    tool_calls: calls_count,
                },
            }
        })
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_in_quickjs(
    code: String,
    bindings: Vec<ToolBinding>,
    invoker: Arc<dyn ToolInvoker>,
    outer_handle: Handle,
    config: ExecutionConfig,
    console: ConsoleCollector,
    tool_calls: Arc<AtomicUsize>,
    interrupt_reason: Arc<Mutex<Option<ExecutionErrorKind>>>,
    last_tool_error: Arc<Mutex<Option<(ExecutionErrorKind, String)>>>,
) -> Result<Value, ExecuteError> {
    let runtime = AsyncRuntime::new().map_err(|e| ExecuteError {
        kind: ExecutionErrorKind::Internal,
        message: format!("failed to initialize QuickJS runtime: {e}"),
        stack: None,
    })?;

    runtime.set_memory_limit(config.memory_limit).await;
    runtime.set_max_stack_size(config.max_stack_size).await;

    let steps = Arc::new(AtomicU64::new(0));
    let deadline = Instant::now() + config.timeout;
    let max_steps = config.max_steps;
    let reason_for_cb = Arc::clone(&interrupt_reason);

    runtime
        .set_interrupt_handler(Some(Box::new(move || {
            if Instant::now() >= deadline {
                if let Ok(mut guard) = reason_for_cb.lock()
                    && guard.is_none()
                {
                    *guard = Some(ExecutionErrorKind::Timeout);
                }
                return true;
            }
            if max_steps > 0 && steps.fetch_add(1, Ordering::Relaxed) + 1 >= max_steps {
                if let Ok(mut guard) = reason_for_cb.lock()
                    && guard.is_none()
                {
                    *guard = Some(ExecutionErrorKind::StepLimit);
                }
                return true;
            }
            false
        })))
        .await;

    let context = AsyncContext::full(&runtime).await.map_err(|e| ExecuteError {
        kind: ExecutionErrorKind::Internal,
        message: format!("failed to initialize QuickJS context: {e}"),
        stack: None,
    })?;

    let binding_map: Arc<HashMap<String, ToolBinding>> =
        Arc::new(bindings.iter().map(|b| (b.mcp_name.clone(), b.clone())).collect());

    let binding_specs: Vec<(String, Vec<String>)> =
        bindings.iter().map(|b| (b.mcp_name.clone(), b.path_segments.clone())).collect();
    let specs_json = serde_json::to_string(&binding_specs).unwrap_or_else(|_| "[]".to_string());

    let result = context
        .async_with(async |ctx| -> Result<Value, ExecuteError> {
            // 1. Build hidden console emitter function.
            let console_for_fn = console.clone();
            let log_fn = Function::new(ctx.clone(), move |level_str: String, msg: String| {
                let level = match level_str.as_str() {
                    "info" => ConsoleLevel::Info,
                    "warn" => ConsoleLevel::Warn,
                    "error" => ConsoleLevel::Error,
                    "debug" => ConsoleLevel::Debug,
                    _ => ConsoleLevel::Log,
                };
                console_for_fn.push(level, msg);
            })
            .map_err(|e| internal_err("failed to bind console emitter", e))?;

            // 2. Build hidden async MCP tool invoker function.
            let invoker_for_fn = Arc::clone(&invoker);
            let handle_for_fn = outer_handle.clone();
            let map_for_fn = Arc::clone(&binding_map);
            let calls_for_fn = Arc::clone(&tool_calls);
            let err_for_fn = Arc::clone(&last_tool_error);
            let cfg_for_fn = config.clone();

            let invoke_fn = Function::new(
                ctx.clone(),
                Async(move |mcp_name: String, args_json: String| {
                    let invoker = Arc::clone(&invoker_for_fn);
                    let handle = handle_for_fn.clone();
                    let bindings = Arc::clone(&map_for_fn);
                    let calls = Arc::clone(&calls_for_fn);
                    let last_err = Arc::clone(&err_for_fn);
                    let cfg = cfg_for_fn.clone();

                    async move {
                        let resp = invoke_tool_checked(
                            &mcp_name,
                            &args_json,
                            &bindings,
                            &invoker,
                            &handle,
                            &calls,
                            &cfg,
                        )
                        .await;

                        match resp {
                            Ok(val) => {
                                serde_json::json!({ "ok": true, "value": val }).to_string()
                            }
                            Err((kind, message)) => {
                                if let Ok(mut guard) = last_err.lock() {
                                    *guard = Some((kind, message.clone()));
                                }
                                serde_json::json!({
                                    "ok": false,
                                    "kind": kind.to_string(),
                                    "message": message,
                                })
                                .to_string()
                            }
                        }
                    }
                }),
            )
            .map_err(|e| internal_err("failed to bind tool invoker", e))?;

            // 3. Bootstrap `globalThis.console` and `globalThis.<namespace>.*` inside a private closure
            //    so user scripts cannot access raw host hooks.
            let bootstrap_fn: Function = ctx
                .eval(BOOTSTRAP_JS)
                .catch(&ctx)
                .map_err(|e| map_caught_error(e, &interrupt_reason, &last_tool_error, &config))?;

            let _: JsValue = bootstrap_fn
                .call((log_fn, invoke_fn, specs_json))
                .catch(&ctx)
                .map_err(|e| map_caught_error(e, &interrupt_reason, &last_tool_error, &config))?;

            // 4. Wrap and evaluate user code in an async IIFE, awaiting completion.
            let wrapped = format!(
                "(async () => {{\n{code}\n}})().then((__res) => __res === undefined ? \"null\" : JSON.stringify(__res))"
            );

            let promise: Promise = ctx
                .eval(wrapped.as_bytes())
                .catch(&ctx)
                .map_err(|e| map_caught_error(e, &interrupt_reason, &last_tool_error, &config))?;

            let json_str: String = promise
                .into_future()
                .await
                .catch(&ctx)
                .map_err(|e| map_caught_error(e, &interrupt_reason, &last_tool_error, &config))?;

            serde_json::from_str::<Value>(&json_str).map_err(|e| ExecuteError {
                kind: ExecutionErrorKind::RuntimeError,
                message: format!("failed to serialize script return value as JSON: {e}"),
                stack: None,
            })
        })
        .await;

    // Drain any remaining runtime microtasks cleanly before drop.
    let _ = runtime.idle().await;
    match result {
        Ok(inner) => inner,
        Err(job_err) => Err(ExecuteError {
            kind: ExecutionErrorKind::Internal,
            message: format!("QuickJS async job error: {job_err}"),
            stack: None,
        }),
    }
}

async fn invoke_tool_checked(
    mcp_name: &str,
    args_json: &str,
    bindings: &HashMap<String, ToolBinding>,
    invoker: &Arc<dyn ToolInvoker>,
    outer_handle: &Handle,
    tool_calls: &AtomicUsize,
    config: &ExecutionConfig,
) -> Result<Value, (ExecutionErrorKind, String)> {
    let Some(binding) = bindings.get(mcp_name) else {
        return Err((
            ExecutionErrorKind::PolicyDenied,
            format!("tool '{mcp_name}' is not authorized in code mode"),
        ));
    };

    if config.read_only_only {
        let is_ro = binding.annotations.as_ref().and_then(|a| a.read_only_hint) == Some(true);
        if !is_ro {
            return Err((
                ExecutionErrorKind::PolicyDenied,
                format!(
                    "tool '{mcp_name}' blocked by read_only_only sandbox policy (read_only_hint != true)"
                ),
            ));
        }
    }

    if config.deny_destructive {
        let is_destructive =
            binding.annotations.as_ref().and_then(|a| a.destructive_hint) == Some(true);
        if is_destructive {
            return Err((
                ExecutionErrorKind::PolicyDenied,
                format!(
                    "tool '{mcp_name}' blocked by deny_destructive sandbox policy (destructive_hint == true)"
                ),
            ));
        }
    }

    let prev = tool_calls.fetch_add(1, Ordering::Relaxed);
    if prev >= config.max_tool_calls {
        tool_calls.fetch_sub(1, Ordering::Relaxed);
        return Err((
            ExecutionErrorKind::ToolCallLimit,
            format!(
                "exceeded maximum tool calls limit ({}) in a single execution",
                config.max_tool_calls
            ),
        ));
    }

    let arguments: Option<Map<String, Value>> = if args_json.trim().is_empty() {
        None
    } else {
        match serde_json::from_str::<Value>(args_json) {
            Ok(Value::Null) => None,
            Ok(Value::Object(map)) => Some(map),
            Ok(other) => {
                return Err((
                    ExecutionErrorKind::RuntimeError,
                    format!(
                        "tool '{mcp_name}' expects an object argument, got {}",
                        json_type_name(&other)
                    ),
                ));
            }
            Err(e) => {
                return Err((
                    ExecutionErrorKind::RuntimeError,
                    format!("failed to parse arguments for tool '{mcp_name}': {e}"),
                ));
            }
        }
    };

    let invoker_owned = Arc::clone(invoker);
    let name_owned = mcp_name.to_string();

    let call_result = outer_handle
        .spawn(async move { invoker_owned.invoke(&name_owned, arguments).await })
        .await
        .map_err(|e| (ExecutionErrorKind::Internal, format!("tool invocation task failed: {e}")))?;

    call_result.map_err(|e| (e.kind, e.message))
}

fn map_caught_error(
    caught: CaughtError<'_>,
    interrupt_reason: &Mutex<Option<ExecutionErrorKind>>,
    last_tool_error: &Mutex<Option<(ExecutionErrorKind, String)>>,
    config: &ExecutionConfig,
) -> ExecuteError {
    if let Ok(guard) = interrupt_reason.lock()
        && let Some(kind) = *guard
    {
        let message = match kind {
            ExecutionErrorKind::Timeout => {
                format!("execution timed out after {}ms", config.timeout.as_millis())
            }
            ExecutionErrorKind::StepLimit => {
                format!("execution exceeded max_steps budget ({})", config.max_steps)
            }
            other => format!("execution interrupted ({other})"),
        };
        return ExecuteError { kind, message, stack: None };
    }

    match caught {
        CaughtError::Exception(exc) => {
            let msg = exc.message().unwrap_or_else(|| exc.to_string());
            let stack = exc.stack().filter(|s| !s.trim().is_empty());

            // Check if this uncaught JS error originated from a structured tool/policy error.
            if let Ok(guard) = last_tool_error.lock()
                && let Some((kind, last_msg)) = guard.as_ref()
                && msg.contains(last_msg.as_str())
            {
                return ExecuteError { kind: *kind, message: msg, stack };
            }

            let lower = msg.to_ascii_lowercase();
            let kind = if lower.contains("out of memory") {
                ExecutionErrorKind::MemoryLimit
            } else if lower.contains("interrupted") {
                ExecutionErrorKind::Timeout
            } else if lower.contains("syntaxerror")
                || lower.contains("unexpected token")
                || lower.contains("expecting")
            {
                ExecutionErrorKind::SyntaxError
            } else {
                ExecutionErrorKind::RuntimeError
            };

            ExecuteError { kind, message: msg, stack }
        }
        CaughtError::Value(val) => {
            if val.is_null() {
                ExecuteError {
                    kind: ExecutionErrorKind::MemoryLimit,
                    message: format!(
                        "execution exceeded memory limit ({} bytes)",
                        config.memory_limit
                    ),
                    stack: None,
                }
            } else {
                ExecuteError {
                    kind: ExecutionErrorKind::RuntimeError,
                    message: format!("uncaught thrown value: {val:?}"),
                    stack: None,
                }
            }
        }
        CaughtError::Error(err) => {
            let msg = err.to_string();
            let lower = msg.to_ascii_lowercase();
            let kind = if lower.contains("out of memory") {
                ExecutionErrorKind::MemoryLimit
            } else if lower.contains("interrupted") {
                ExecutionErrorKind::Timeout
            } else {
                ExecutionErrorKind::RuntimeError
            };
            ExecuteError { kind, message: msg, stack: None }
        }
    }
}

fn internal_err(ctx_msg: &str, err: rquickjs::Error) -> ExecuteError {
    ExecuteError {
        kind: ExecutionErrorKind::Internal,
        message: format!("{ctx_msg}: {err}"),
        stack: None,
    }
}

fn json_type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// Private bootstrap closure that installs `globalThis.console` and the nested
/// `globalThis.<namespace>.<group>.<fn>` async tool proxies without exposing raw host hooks.
const BOOTSTRAP_JS: &str = r#"
(function (__emitLog, __invokeTool, specsJson) {
  function safeStringify(val) {
    if (typeof val === "string") return val;
    if (val === undefined) return "undefined";
    if (val === null) return "null";
    if (typeof val === "bigint") return val.toString() + "n";
    if (val instanceof Error) return val.stack || (val.name + ": " + val.message);
    const seen = new WeakSet();
    try {
      return JSON.stringify(val, function (_k, v) {
        if (typeof v === "bigint") return v.toString() + "n";
        if (typeof v === "object" && v !== null) {
          if (seen.has(v)) return "[Circular]";
          seen.add(v);
        }
        return v;
      });
    } catch (_e) {
      return String(val);
    }
  }

  function formatArgs(args) {
    const parts = [];
    for (let i = 0; i < args.length; i++) {
      parts.push(safeStringify(args[i]));
    }
    return parts.join(" ");
  }

  globalThis.console = Object.freeze({
    log: (...args) => __emitLog("log", formatArgs(args)),
    info: (...args) => __emitLog("info", formatArgs(args)),
    warn: (...args) => __emitLog("warn", formatArgs(args)),
    error: (...args) => __emitLog("error", formatArgs(args)),
    debug: (...args) => __emitLog("debug", formatArgs(args)),
  });

  const specs = JSON.parse(specsJson);
  for (const [mcpName, segments] of specs) {
    if (!Array.isArray(segments) || segments.length === 0) continue;
    let cursor = globalThis;
    for (let i = 0; i < segments.length - 1; i++) {
      const seg = segments[i];
      if (typeof cursor[seg] !== "object" || cursor[seg] === null) {
        cursor[seg] = {};
      }
      cursor = cursor[seg];
    }
    const fnName = segments[segments.length - 1];
    cursor[fnName] = async function (input) {
      const payload = input === undefined ? "" : JSON.stringify(input);
      const raw = await __invokeTool(mcpName, payload);
      const parsed = JSON.parse(raw);
      if (!parsed.ok) {
        const err = new Error(parsed.message || "Tool call failed");
        err.kind = parsed.kind || "tool_error";
        throw err;
      }
      return parsed.value;
    };
  }
})
"#;

#[allow(dead_code)]
fn _assert_ctx_send(_: &Ctx<'_>) {}
