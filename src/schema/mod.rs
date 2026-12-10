//! Standalone JSON Schema to TypeScript `.d.ts` conversion and identifier sanitization.
//!
//! This module can be used independently of the QuickJS runtime or BM25F search engine to
//! render TypeScript declarations for any slice of [`rmcp::model::Tool`] definitions.

pub mod sanitize;
pub mod ts_gen;

pub use sanitize::{is_reserved_word, is_valid_js_identifier, sanitize_identifier, to_pascal_case};
pub use ts_gen::{
    TsGenOptions, find_dangling_refs, format_annotation_badges, format_annotation_pairs,
    generate_dts,
};
