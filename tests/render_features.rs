#[cfg(feature = "templates")]
use rmcp_codemode::AskamaRenderer;
use rmcp_codemode::{ConsoleEntry, ExecuteOutput, OutputRenderer, PlainTextRenderer, RenderConfig};

fn output() -> ExecuteOutput {
    ExecuteOutput {
        ok: true,
        result: serde_json::json!({"answer": 42}),
        error: None,
        logs: Vec::<ConsoleEntry>::new(),
        logs_truncated: false,
        duration_ms: 0,
        tool_calls: 0,
    }
}

#[test]
fn plain_text_renderer_works_without_templates() {
    let text = PlainTextRenderer
        .render_execute(&output(), "execute_code", &RenderConfig::default())
        .unwrap();
    assert!(text.contains("Result:"), "{text}");
    assert!(text.contains("\"answer\": 42"), "{text}");
}

#[cfg(feature = "templates")]
#[test]
fn askama_renderer_works_when_templates_are_enabled() {
    let text =
        AskamaRenderer.render_execute(&output(), "execute_code", &RenderConfig::default()).unwrap();
    assert!(text.contains("Execution Succeeded"), "{text}");
    assert!(text.contains("\"answer\": 42"), "{text}");
}
