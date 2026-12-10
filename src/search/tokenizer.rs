//! Unicode-aware tokenizer with identifier splitting, CJK bigrams, and stop-word filtering.

use std::collections::HashSet;

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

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
        Self {
            stop_words: stop_words
                .into_iter()
                .map(|s| {
                    let word = s.into();
                    normalize_word(&word).to_lowercase()
                })
                .collect(),
        }
    }

    /// Tokenizes text into normalized search terms.
    ///
    /// - Splits Unicode identifiers on separators and `camelCase` / `PascalCase` boundaries.
    /// - Uses Unicode lowercase plus NFKD diacritic removal, so composed/decomposed accents match.
    /// - Emits character bigrams (and unigrams for single-character runs) for CJK text.
    /// - Applies conservative English plural normalization and removes configured stop words.
    ///
    /// This is not locale-aware full case folding or transliteration. Scripts requiring lexical
    /// segmentation without a dedicated tokenizer still use contiguous runs.
    #[must_use]
    pub fn tokenize(&self, text: &str) -> Vec<String> {
        let mut tokens = Vec::new();
        let mut word_buf = String::new();
        let mut cjk_buf: Vec<char> = Vec::new();

        for ch in text.chars() {
            if is_cjk(ch) {
                flush_word(&mut word_buf, &self.stop_words, &mut tokens);
                cjk_buf.push(ch);
            } else if ch.is_alphanumeric() || (is_combining_mark(ch) && !word_buf.is_empty()) {
                flush_cjk(&mut cjk_buf, &mut tokens);
                word_buf.push(ch);
            } else {
                flush_word(&mut word_buf, &self.stop_words, &mut tokens);
                flush_cjk(&mut cjk_buf, &mut tokens);
            }
        }

        flush_word(&mut word_buf, &self.stop_words, &mut tokens);
        flush_cjk(&mut cjk_buf, &mut tokens);
        tokens
    }
}

fn normalize_word(word: &str) -> String {
    word.nfkd().filter(|ch| !is_combining_mark(*ch)).collect()
}

fn flush_word(buf: &mut String, stop_words: &HashSet<String>, out: &mut Vec<String>) {
    if buf.is_empty() {
        return;
    }
    let normalized = normalize_word(buf);
    for part in split_camel_case(&normalized) {
        let lower = part.to_lowercase();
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
    let mut parts = Vec::new();
    let mut iter = s.char_indices().peekable();
    let Some((_, mut prev)) = iter.next() else {
        return parts;
    };
    let mut start = 0usize;

    while let Some((idx, curr)) = iter.next() {
        let next = iter.peek().map(|(_, ch)| *ch);
        let boundary = (prev.is_lowercase() && curr.is_uppercase())
            || (prev.is_numeric() && curr.is_alphabetic())
            || (prev.is_alphabetic() && curr.is_numeric())
            || (prev.is_uppercase() && curr.is_uppercase() && next.is_some_and(char::is_lowercase));

        if boundary {
            parts.push(&s[start..idx]);
            start = idx;
        }
        prev = curr;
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
