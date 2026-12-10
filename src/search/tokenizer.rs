//! Identifier-aware tokenizer with CJK bigram support and tool-domain stop-word filtering.

use std::collections::HashSet;

/// Technical singular words ending in `s` that must not be plural-stripped.
const SINGULAR_EXCEPTIONS: &[&str] = &[
    "address",
    "alias",
    "aws",
    "dns",
    "gcs",
    "https",
    "k8s",
    "kubernetes",
    "macos",
    "nfs",
    "postgres",
    "prometheus",
    "redis",
    "series",
    "status",
    "tls",
    "windows",
];

/// Tokenizer tailored for MCP tool names, descriptions, and JSON Schema fields.
#[derive(Debug, Clone)]
pub struct Tokenizer {
    stop_words: HashSet<String>,
}

impl Tokenizer {
    /// Builds a [`Tokenizer`] with the given stop-word list.
    #[must_use]
    pub fn new<I, S>(stop_words: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self { stop_words: stop_words.into_iter().map(|s| s.into().to_ascii_lowercase()).collect() }
    }

    /// Tokenizes arbitrary text into normalized search terms.
    ///
    /// - Splits ASCII identifiers on separators (`.`, `_`, `-`, `/`, `:`, whitespace) and
    ///   `camelCase` / `PascalCase` boundaries.
    /// - Emits character bigrams (and unigrams for single-character runs) for CJK text.
    /// - Applies conservative English plural normalization and removes configured stop words.
    #[must_use]
    pub fn tokenize(&self, text: &str) -> Vec<String> {
        let mut tokens = Vec::new();
        let mut ascii_buf = String::new();
        let mut cjk_buf: Vec<char> = Vec::new();

        for ch in text.chars() {
            if is_cjk(ch) {
                flush_ascii(&mut ascii_buf, &self.stop_words, &mut tokens);
                cjk_buf.push(ch);
            } else if ch.is_ascii_alphanumeric() {
                flush_cjk(&mut cjk_buf, &mut tokens);
                ascii_buf.push(ch);
            } else {
                flush_ascii(&mut ascii_buf, &self.stop_words, &mut tokens);
                flush_cjk(&mut cjk_buf, &mut tokens);
            }
        }

        flush_ascii(&mut ascii_buf, &self.stop_words, &mut tokens);
        flush_cjk(&mut cjk_buf, &mut tokens);
        tokens
    }
}

fn flush_ascii(buf: &mut String, stop_words: &HashSet<String>, out: &mut Vec<String>) {
    if buf.is_empty() {
        return;
    }
    for part in split_camel_case(buf) {
        let lower = part.to_ascii_lowercase();
        let norm = normalize_english_plural(&lower);
        if norm.is_empty() || stop_words.contains(&norm) {
            continue;
        }
        out.push(norm);
    }
    buf.clear();
}

fn flush_cjk(buf: &mut Vec<char>, out: &mut Vec<String>) {
    if buf.is_empty() {
        return;
    }
    if buf.len() == 1 {
        out.push(buf[0].to_string());
    } else {
        for pair in buf.windows(2) {
            let mut s = String::with_capacity(8);
            s.push(pair[0]);
            s.push(pair[1]);
            out.push(s);
        }
    }
    buf.clear();
}

/// Splits `camelCase`, `PascalCase`, and `HTTPRequest` style runs into sub-words.
fn split_camel_case(s: &str) -> Vec<&str> {
    let bytes = s.as_bytes();
    if bytes.is_empty() {
        return Vec::new();
    }
    let mut parts = Vec::new();
    let mut start = 0usize;

    for i in 1..bytes.len() {
        let prev = bytes[i - 1];
        let curr = bytes[i];
        let next = bytes.get(i + 1).copied();

        let boundary = (prev.is_ascii_lowercase() && curr.is_ascii_uppercase())
            || (prev.is_ascii_digit() && curr.is_ascii_alphabetic())
            || (prev.is_ascii_alphabetic() && curr.is_ascii_digit())
            || (prev.is_ascii_uppercase()
                && curr.is_ascii_uppercase()
                && next.is_some_and(|n| n.is_ascii_lowercase()));

        if boundary {
            parts.push(&s[start..i]);
            start = i;
        }
    }
    parts.push(&s[start..]);
    parts
}

/// Conservative English plural normalizer that avoids mangling technical terms (`postgres`, `redis`, `kubernetes`, `status`).
fn normalize_english_plural(word: &str) -> String {
    if word.len() <= 3 || SINGULAR_EXCEPTIONS.binary_search(&word).is_ok() {
        return word.to_string();
    }
    if let Some(stem) = word.strip_suffix("ies")
        && stem.len() >= 2
    {
        return format!("{stem}y");
    }
    if word.ends_with("sses")
        || word.ends_with("xes")
        || word.ends_with("zes")
        || word.ends_with("ches")
        || word.ends_with("shes")
    {
        return word[..word.len() - 2].to_string();
    }
    if word.ends_with('s')
        && !word.ends_with("ss")
        && !word.ends_with("us")
        && !word.ends_with("is")
    {
        return word[..word.len() - 1].to_string();
    }
    word.to_string()
}

fn is_cjk(ch: char) -> bool {
    matches!(
        ch as u32,
        0x4E00..=0x9FFF
            | 0x3400..=0x4DBF
            | 0x3040..=0x309F
            | 0x30A0..=0x30FF
            | 0xAC00..=0xD7AF
    )
}
