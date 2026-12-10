use rmcp::handler::server::tool::schema_for_type;
use rmcp::model::Tool;
use rmcp_codemode::{
    Bm25fSearcher, IndexedTool, SearchConfig, SearchQuery, Tokenizer, ToolSearcher,
};
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Deserialize, JsonSchema)]
#[allow(dead_code)]
struct CreatePrArgs {
    /// Target repository name.
    repo: String,
    /// Pull request branch head.
    head_branch: String,
}

#[derive(Deserialize, JsonSchema)]
#[allow(dead_code)]
struct ReviewPrArgs {
    /// Pull request number to approve or request changes on.
    pull_number: u64,
    /// Review verdict comment.
    review_body: String,
}

#[derive(Deserialize, JsonSchema)]
#[allow(dead_code)]
struct SendEmailArgs {
    /// Recipient inbox address.
    recipient: String,
    /// Mail body text.
    message_text: String,
}

fn indexed(name: &str, desc: &str, schema: std::sync::Arc<rmcp::model::JsonObject>) -> IndexedTool {
    let parts: Vec<String> = name.split('.').map(ToString::to_string).collect();
    let group_segments = if parts.len() > 1 { parts[..parts.len() - 1].to_vec() } else { vec![] };
    IndexedTool {
        tool: Tool::new(name.to_string(), desc.to_string(), schema),
        js_path: format!("tools.{name}"),
        group_segments,
    }
}

fn sample_searcher() -> Bm25fSearcher {
    let entries = vec![
        indexed(
            "github.pr.create",
            "Create a new pull request for the repository.",
            schema_for_type::<CreatePrArgs>(),
        ),
        indexed(
            "github.pr.review",
            "Submit a code review on an open pull request.",
            schema_for_type::<ReviewPrArgs>(),
        ),
        indexed(
            "github.issue.list",
            "List open issues in a repository.",
            schema_for_type::<CreatePrArgs>(),
        ),
        indexed(
            "gmail.send_email",
            "Send an email message to a recipient.",
            schema_for_type::<SendEmailArgs>(),
        ),
        indexed(
            "crm.customer.query",
            "查询客户订单与账单信息。",
            schema_for_type::<SendEmailArgs>(),
        ),
    ];
    Bm25fSearcher::build(entries, SearchConfig::default(), "tools")
}

#[test]
fn tokenizer_splits_identifiers_removes_stop_words_and_preserves_tech_terms() {
    let tok = Tokenizer::new(rmcp_codemode::DEFAULT_STOP_WORDS.iter().copied());
    let tokens = tok.tokenize("createPullRequest for the github.pr_list of issues");
    assert!(tokens.contains(&"create".to_string()));
    assert!(tokens.contains(&"pull".to_string()));
    assert!(tokens.contains(&"request".to_string()));
    assert!(tokens.contains(&"github".to_string()));
    assert!(tokens.contains(&"list".to_string()));
    assert!(tokens.contains(&"issue".to_string())); // plural normalized
    assert!(!tokens.contains(&"for".to_string()));
    assert!(!tokens.contains(&"the".to_string()));
    assert!(!tokens.contains(&"of".to_string()));

    // Technical terms ending in `s` must NOT be mangled by singularization.
    let tech = tok.tokenize("postgres kubernetes redis status address aws dns https");
    for expected in ["postgres", "kubernetes", "redis", "status", "address", "aws", "dns", "https"]
    {
        assert!(
            tech.contains(&expected.to_string()),
            "expected technical token '{expected}' to be preserved, got: {tech:?}"
        );
    }
}

#[test]
fn bm25f_ranks_name_and_schema_matches_accurately() {
    let searcher = sample_searcher();

    // Query targeting pull request creation: github.pr.create should rank #1.
    let res = searcher
        .search(&SearchQuery { query: Some("create pull request".into()), ..Default::default() });
    assert!(!res.hits.is_empty());
    assert_eq!(res.hits[0].mcp_name, "github.pr.create");

    // Query matching schema field description ("verdict") should find github.pr.review.
    let res = searcher.search(&SearchQuery { query: Some("verdict".into()), ..Default::default() });
    assert_eq!(res.hits.len(), 1);
    assert_eq!(res.hits[0].mcp_name, "github.pr.review");

    // CJK bigram query should find Chinese-documented CRM tool.
    let res =
        searcher.search(&SearchQuery { query: Some("客户订单".into()), ..Default::default() });
    assert_eq!(res.hits.len(), 1);
    assert_eq!(res.hits[0].mcp_name, "crm.customer.query");
}

#[test]
fn group_glob_filtering_and_inline_glob_detection() {
    let searcher = sample_searcher();

    // Explicit group glob "github.pr.*".
    let res =
        searcher.search(&SearchQuery { group: Some("github.pr.*".into()), ..Default::default() });
    assert_eq!(res.resolved_group.as_deref(), Some("github.pr"));
    let names: Vec<&str> = res.hits.iter().map(|h| h.mcp_name.as_str()).collect();
    assert_eq!(names, vec!["github.pr.create", "github.pr.review"]);

    // Inline glob passed inside `query` ("github.*") should auto-resolve to group filter.
    let res =
        searcher.search(&SearchQuery { query: Some("github.*".into()), ..Default::default() });
    assert_eq!(res.resolved_group.as_deref(), Some("github"));
    assert_eq!(res.total_matched, 3);

    // Combined group + keyword query.
    let res = searcher.search(&SearchQuery {
        group: Some("github.pr.*".into()),
        query: Some("review".into()),
        ..Default::default()
    });
    assert_eq!(res.hits.len(), 1);
    assert_eq!(res.hits[0].mcp_name, "github.pr.review");
}

#[test]
fn exact_tools_lookup_tracks_hits_and_missing_names() {
    let searcher = sample_searcher();
    let res = searcher.search(&SearchQuery {
        tools: Some(vec![
            "github.pr.create".into(),
            "tools.gmail.send_email".into(),
            "nonexistent.tool".into(),
        ]),
        ..Default::default()
    });

    let names: Vec<&str> = res.hits.iter().map(|h| h.mcp_name.as_str()).collect();
    assert_eq!(names, vec!["github.pr.create", "gmail.send_email"]);
    assert_eq!(res.not_found, vec!["nonexistent.tool"]);
}

#[test]
fn zero_max_limit_is_defensively_clamped_to_one() {
    let entries = vec![
        indexed("alpha.one", "First", schema_for_type::<CreatePrArgs>()),
        indexed("alpha.two", "Second", schema_for_type::<CreatePrArgs>()),
    ];
    let config = SearchConfig { max_limit: 0, ..SearchConfig::default() };
    let searcher = Bm25fSearcher::build(entries, config, "tools");

    let res = searcher.search(&SearchQuery::default());
    assert_eq!(res.hits.len(), 1);
    assert_eq!(res.total_matched, 2);

    let res = searcher.search(&SearchQuery { limit: Some(0), ..Default::default() });
    assert_eq!(res.hits.len(), 1);
    assert_eq!(res.total_matched, 2);
}

#[test]
fn unicode_tokenizer_normalizes_scripts_accents_and_identifier_boundaries() {
    let tok = Tokenizer::new(rmcp_codemode::DEFAULT_STOP_WORDS.iter().copied());

    assert_eq!(tok.tokenize("Поиск заказов"), vec!["поиск", "заказов"]);
    assert_eq!(tok.tokenize("ПОИСК"), vec!["поиск"]);
    assert_eq!(tok.tokenize("Café Résumé naïve Über"), vec!["cafe", "resume", "naive", "uber"]);
    assert_eq!(tok.tokenize("CaféRésumé"), vec!["cafe", "resume"]);
    assert_eq!(tok.tokenize("Cafe\u{0301}"), vec!["cafe"]);
    assert_eq!(tok.tokenize("ＦＯＯ"), vec!["foo"]);
    let cjk = tok.tokenize("客户订单");
    #[cfg(feature = "search-zh")]
    assert_eq!(cjk, vec!["客户", "订单"]);
    #[cfg(not(feature = "search-zh"))]
    assert_eq!(cjk, vec!["客户", "户订", "订单"]);
    assert_eq!(tok.tokenize("HTTPRequest"), vec!["http", "request"]);

    let tok = Tokenizer::new(["CAFÉ", "ПОИСК"]);
    assert!(tok.tokenize("Café Поиск").is_empty());
}

#[test]
fn unicode_queries_match_instead_of_browsing_all() {
    let entries = vec![
        indexed("docs.search", "Поиск заказов и клиентов.", schema_for_type::<CreatePrArgs>()),
        indexed("food.menu", "Café menu with résumé uploads.", schema_for_type::<SendEmailArgs>()),
        indexed("github.pr.create", "Create a pull request.", schema_for_type::<CreatePrArgs>()),
    ];
    let searcher = Bm25fSearcher::build(entries, SearchConfig::default(), "tools");

    for query in ["Заказов", "ПОИСК"] {
        let res = searcher.search(&SearchQuery { query: Some(query.into()), ..Default::default() });
        assert_eq!(res.hits.len(), 1, "query={query}");
        assert_eq!(res.hits[0].mcp_name, "docs.search");
        assert!(res.hits[0].score > 0.0);
    }

    for query in ["CAFÉ", "cafe", "Cafe\u{0301}"] {
        let res = searcher.search(&SearchQuery { query: Some(query.into()), ..Default::default() });
        assert_eq!(res.hits.len(), 1, "query={query}");
        assert_eq!(res.hits[0].mcp_name, "food.menu");
        assert!(res.hits[0].score > 0.0);
    }
}

#[test]
fn nonblank_tokenless_queries_return_empty_instead_of_browsing_all() {
    let searcher = sample_searcher();

    for query in ["the and of", "!!!", "🙂"] {
        let res = searcher.search(&SearchQuery { query: Some(query.into()), ..Default::default() });
        assert!(res.hits.is_empty(), "query={query}");
        assert_eq!(res.total_matched, 0, "query={query}");
    }

    let res = searcher.search(&SearchQuery {
        query: Some("the".into()),
        group: Some("github".into()),
        ..Default::default()
    });
    assert!(res.hits.is_empty());
    assert_eq!(res.resolved_group.as_deref(), Some("github"));

    for query in [None, Some(String::new()), Some("   ".into()), Some("*".into())] {
        let res = searcher.search(&SearchQuery { query, ..Default::default() });
        assert_eq!(res.total_matched, 5);
    }
}

#[cfg(not(feature = "search-zh"))]
#[test]
fn han_uses_bigrams_when_jieba_is_disabled() {
    let tokenizer = Tokenizer::new(rmcp_codemode::DEFAULT_STOP_WORDS.iter().copied());
    assert_eq!(tokenizer.tokenize_query("南京市"), ["南京", "京市"]);
    assert_eq!(tokenizer.tokenize_index("南京市"), ["南京", "京市"]);
    assert_eq!(tokenizer.tokenize("南京市"), tokenizer.tokenize_query("南京市"));
}
