#[cfg(feature = "templates")]
use rmcp_codemode::AskamaRenderer;
use rmcp_codemode::{OutputRenderer, PlainTextRenderer, SearchConciseView, SearchDetailedView};

fn concise_view(group: Option<&str>) -> SearchConciseView {
    SearchConciseView {
        group: group.map(str::to_string),
        matched: vec![],
        total_matched: 0,
        not_found: vec!["missing.tool".into()],
        available_groups: vec!["github".into(), "gmail".into()],
        search_tool_name: "search_tools".into(),
        execute_tool_name: "execute_code".into(),
    }
}

fn detailed_view() -> SearchDetailedView {
    SearchDetailedView {
        matched_count: 0,
        total_matched: 0,
        dts: String::new(),
        not_found: vec!["missing.tool".into()],
        available_groups: vec!["github".into(), "gmail".into()],
        execute_tool_name: "execute_code".into(),
    }
}

#[test]
fn plaintext_empty_concise_without_group_matches_askama() {
    let view = concise_view(None);
    let plain = PlainTextRenderer.render_search_concise(&view).unwrap();
    assert_eq!(
        plain,
        "Matched 0 of 0 tool(s):\n\nNo matching tools found. Available groups: github, gmail.\nNot found: missing.tool"
    );
    #[cfg(feature = "templates")]
    assert_eq!(AskamaRenderer.render_search_concise(&view).unwrap(), plain);
}

#[test]
fn plaintext_empty_concise_with_group_matches_askama() {
    let view = concise_view(Some("github"));
    let plain = PlainTextRenderer.render_search_concise(&view).unwrap();
    assert_eq!(
        plain,
        "Tools in group `github` (0 of 0 shown):\n\nNo matching tools found. Available groups: github, gmail.\nNot found: missing.tool"
    );
    #[cfg(feature = "templates")]
    assert_eq!(AskamaRenderer.render_search_concise(&view).unwrap(), plain);
}

#[test]
fn plaintext_empty_concise_can_omit_optional_hints() {
    let mut view = concise_view(None);
    view.available_groups.clear();
    view.not_found.clear();
    let plain = PlainTextRenderer.render_search_concise(&view).unwrap();
    assert_eq!(plain, "Matched 0 of 0 tool(s):\n\nNo matching tools found.");
    #[cfg(feature = "templates")]
    assert_eq!(AskamaRenderer.render_search_concise(&view).unwrap(), plain);
}

#[test]
fn plaintext_empty_detailed_matches_askama() {
    let view = detailed_view();
    let plain = PlainTextRenderer.render_search_detailed(&view).unwrap();
    assert_eq!(
        plain,
        "No matching tools found. Available groups: github, gmail. Not found: missing.tool."
    );
    #[cfg(feature = "templates")]
    assert_eq!(AskamaRenderer.render_search_detailed(&view).unwrap(), plain);
}
