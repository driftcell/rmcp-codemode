use std::fmt;
use std::sync::{Arc, OnceLock};

use jieba_rs::Jieba;

const DOMAIN_WORD_FREQ: usize = 100_000;
static DEFAULT_JIEBA: OnceLock<Jieba> = OnceLock::new();

#[derive(Clone, Default)]
pub(super) enum Segmenter {
    #[default]
    Default,
    Custom(Arc<Jieba>),
}

impl Segmenter {
    pub(super) fn new(domain_words: &[String]) -> Self {
        let words: Vec<&str> = domain_words
            .iter()
            .map(String::as_str)
            .map(str::trim)
            .filter(|word| !word.is_empty() && word.chars().all(is_han))
            .collect();
        if words.is_empty() {
            return Self::Default;
        }

        let mut jieba = Jieba::new();
        for word in words {
            jieba.add_word(word, Some(DOMAIN_WORD_FREQ), None);
        }
        Self::Custom(Arc::new(jieba))
    }

    fn jieba(&self) -> &Jieba {
        match self {
            Self::Default => DEFAULT_JIEBA.get_or_init(Jieba::new),
            Self::Custom(jieba) => jieba,
        }
    }

    pub(super) fn index<'a>(&self, run: &'a str) -> Vec<&'a str> {
        self.jieba().cut_for_search(run, true).into_iter().map(|token| token.word).collect()
    }

    pub(super) fn query<'a>(&self, run: &'a str) -> Vec<&'a str> {
        self.jieba().cut(run, true).into_iter().map(|token| token.word).collect()
    }
}

impl fmt::Debug for Segmenter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Default => f.write_str("Default"),
            Self::Custom(_) => f.write_str("Custom"),
        }
    }
}

pub(super) fn is_han(ch: char) -> bool {
    matches!(ch as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF)
}
