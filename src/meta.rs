//! Helpers for attaching and parsing `rmcp-codemode` metadata on `rmcp::model::Tool`.
//!
//! Because `rmcp 3.x`'s `#[tool(meta = ...)]` attribute accepts any expression returning
//! `rmcp::model::MetaObject`, you can annotate tools directly at definition time:
//!
//! ```ignore
//! #[tool(
//!     name = "system.health",
//!     description = "Check server health",
//!     meta = rmcp_codemode::meta::direct(),
//! )]
//! async fn health(&self) -> String {
//!     "ok".into()
//! }
//! ```

use rmcp::model::{JsonObject, MetaObject, Tool};
use serde_json::Value;

use crate::config::Exposure;

/// Metadata key stored in `Tool.meta` (`_meta`) to declare per-tool [`Exposure`].
pub const EXPOSURE_KEY: &str = "rmcp_codemode/exposure";

/// Creates a [`MetaObject`] carrying the given [`Exposure`].
#[must_use]
pub fn exposure(exp: Exposure) -> MetaObject {
    let mut map = JsonObject::new();
    let val = serde_json::to_value(exp).expect("Exposure serialization is infallible");
    map.insert(EXPOSURE_KEY.to_string(), val);
    MetaObject(map)
}

/// Creates a [`MetaObject`] marking a tool as [`Exposure::DIRECT`] (listed & directly callable).
#[must_use]
pub fn direct() -> MetaObject {
    exposure(Exposure::DIRECT)
}

/// Creates a [`MetaObject`] marking a tool as [`Exposure::CODE_MODE_ONLY`].
#[must_use]
pub fn code_mode_only() -> MetaObject {
    exposure(Exposure::CODE_MODE_ONLY)
}

/// Creates a [`MetaObject`] marking a tool as [`Exposure::ALL`] (direct + search + code_mode).
#[must_use]
pub fn all() -> MetaObject {
    exposure(Exposure::ALL)
}

/// Creates a [`MetaObject`] marking a tool as [`Exposure::INTERNAL_CODE_ONLY`].
#[must_use]
pub fn internal_code_only() -> MetaObject {
    exposure(Exposure::INTERNAL_CODE_ONLY)
}

/// Creates a [`MetaObject`] marking a tool as [`Exposure::HIDDEN`].
#[must_use]
pub fn hidden() -> MetaObject {
    exposure(Exposure::HIDDEN)
}

/// Extracts an [`Exposure`] from `tool.meta` if [`EXPOSURE_KEY`] is present.
///
/// Supports both the serialized [`Exposure`] JSON object and shorthand strings
/// (`"direct"`, `"code_mode_only"`, `"all"`, `"internal_code_only"`, `"hidden"`).
#[must_use]
pub fn parse_exposure(tool: &Tool) -> Option<Exposure> {
    let meta = tool.meta.as_ref()?;
    let value = meta.0.get(EXPOSURE_KEY)?;
    match value {
        Value::String(s) => match s.as_str() {
            "direct" => Some(Exposure::DIRECT),
            "code_mode_only" => Some(Exposure::CODE_MODE_ONLY),
            "all" => Some(Exposure::ALL),
            "internal_code_only" => Some(Exposure::INTERNAL_CODE_ONLY),
            "hidden" => Some(Exposure::HIDDEN),
            _ => None,
        },
        other => serde_json::from_value::<Exposure>(other.clone()).ok(),
    }
}

/// Returns a cloned [`Tool`] with the internal [`EXPOSURE_KEY`] entry stripped from `meta`.
#[must_use]
pub fn strip_internal_meta(tool: &Tool) -> Tool {
    let mut cloned = tool.clone();
    if let Some(meta) = &mut cloned.meta {
        meta.0.remove(EXPOSURE_KEY);
        if meta.0.is_empty() {
            cloned.meta = None;
        }
    }
    cloned
}
