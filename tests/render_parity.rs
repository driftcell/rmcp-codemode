#[cfg(feature = "templates")]
use rmcp_codemode::AskamaRenderer;
use rmcp_codemode::{
    BrowseSubgroupView, BrowseToolView, BrowseToolsView, OutputRenderer, PlainTextRenderer,
    SearchConciseView, SearchDetailedView,
};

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

fn browse_view() -> BrowseToolsView {
    BrowseToolsView {
        prefix: Some("github".into()),
        total_tools: 7,
        subgroups: vec![BrowseSubgroupView {
            path: "github.pr".into(),
            count: 6,
            description: Some("Pull requests".into()),
            children_preview: vec!["close".into(), "create".into(), "diff".into()],
            remaining_children: 3,
        }],
        tools: vec![BrowseToolView {
            name: "github.whoami".into(),
            description: "Show the current user.".into(),
        }],
        total_entries: 2,
        displayed_entries: 2,
        search_tool_name: "search_tools".into(),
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

#[test]
fn plaintext_browse_matches_askama() {
    let view = browse_view();
    let plain = PlainTextRenderer.render_browse(&view).unwrap();
    assert_eq!(
        plain,
        "## Group: `github` (7 tools)\n\n### Subgroups\n- `github.pr` (6) — Pull requests (`close`, `create`, `diff`, +3)\n\n### Tools\n- `github.whoami` — Show the current user.\n\nNext step: call `search_tools` with `group: \"...\"` to drill down, or provide `query` to search."
    );
    #[cfg(feature = "templates")]
    assert_eq!(AskamaRenderer.render_browse(&view).unwrap(), plain);
}
