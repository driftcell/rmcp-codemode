use std::sync::Arc;

use rmcp::model::{JsonObject, Tool};
use rmcp_codemode::{
    Bm25fSearcher, DEFAULT_STOP_WORDS, DEFAULT_ZH_STOP_WORDS, IndexedTool, SearchConfig,
    SearchQuery, Tokenizer, ToolSearcher,
};

fn tokenizer() -> Tokenizer {
    Tokenizer::new(DEFAULT_STOP_WORDS.iter().chain(DEFAULT_ZH_STOP_WORDS).copied())
}

#[test]
fn jieba_uses_distinct_query_and_index_modes() {
    let tokenizer = tokenizer();
    assert_eq!(tokenizer.tokenize_query("南京市长江大桥"), ["南京市", "长江大桥"]);
    assert_eq!(
        tokenizer.tokenize_index("南京市长江大桥"),
        ["南京", "京市", "南京市", "长江", "大桥", "长江大桥"]
    );
    assert_eq!(tokenizer.tokenize("南京市长江大桥"), tokenizer.tokenize_query("南京市长江大桥"));
}

#[test]
fn chinese_stop_words_and_mixed_scripts_are_handled() {
    let tokens =
        tokenizer().tokenize_query("createPullRequest 查询客户订单与账单信息 カタカナ 한글 Café");
    assert_eq!(
        tokens,
        [
            "create", "pull", "request", "查询", "客户", "订单", "账单", "信息", "カタ", "タカ",
            "カナ", "한글", "cafe",
        ]
    );
    assert!(!tokens.contains(&"与".to_string()));
    assert!(!tokens.contains(&"询客".to_string()));
}

#[test]
fn custom_domain_words_are_isolated_from_the_default_dictionary() {
    let default = tokenizer();
    let custom = Tokenizer::with_zh_domain_words(
        DEFAULT_STOP_WORDS.iter().chain(DEFAULT_ZH_STOP_WORDS).copied(),
        ["仓库列表"],
    );

    assert_eq!(default.tokenize_query("查看仓库列表"), ["查看", "仓库", "列表"]);
    assert_eq!(custom.tokenize_query("查看仓库列表"), ["查看", "仓库列表"]);
    // Custom dictionaries do not preserve the default static dictionary's search-mode behavior.
    // This fixture keeps both the component words and the injected full domain term.
    assert_eq!(custom.tokenize_index("查看仓库列表"), ["查看", "仓库", "列表", "仓库列表"]);
}

#[test]
fn bm25f_uses_search_mode_for_document_indexing() {
    let tool = Tool::new("geo.bridge", "南京市长江大桥", Arc::new(JsonObject::new()));
    let entries = vec![IndexedTool {
        tool,
        js_path: "tools.geo.bridge".into(),
        group_segments: vec!["geo".into()],
    }];
    let searcher = Bm25fSearcher::build(entries, SearchConfig::default(), "tools");

    let result =
        searcher.search(&SearchQuery { query: Some("长江".into()), ..Default::default() });
    assert_eq!(result.hits.len(), 1);
    assert_eq!(result.hits[0].mcp_name, "geo.bridge");

    let result = searcher.search(&SearchQuery { query: Some("的".into()), ..Default::default() });
    assert_eq!(result.total_matched, 0);
}

#[test]
fn jieba_search_types_are_send_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<jieba_rs::Jieba>();
    assert_send_sync::<Tokenizer>();
    assert_send_sync::<Bm25fSearcher>();
}
