//! Helpers for attaching and parsing Code Mode exposure metadata on rmcp tools.
//!
//! rmcp's `#[tool(meta = ...)]` attribute accepts an expression returning
//! [`rmcp::model::MetaObject`](https://docs.rs/rmcp/3.13.0/rmcp/model/struct.MetaObject.html).
//! Use [`direct`], [`code_mode_only`], [`all`],
//! [`internal_code_only`], [`hidden`], or [`exposure`] to declare per-tool behavior:
//!
//! ```text
//! #[tool(
//!     name = "system.health",
//!     description = "Check server health",
//!     meta = rmcp_codemode::meta::direct(),
//! )]
//! async fn health(&self) -> String { "ok".into() }
//! ```
//!
//! The same helpers work with manually constructed tools, which also makes metadata behavior
//! straightforward to test:
//!
//! ```rust
//! use std::sync::Arc;
//! use rmcp::model::{JsonObject, Tool};
//! use rmcp_codemode::{Exposure, meta};
//!
//! let mut tool = Tool::new(
//!     "system.health",
//!     "Check server health",
//!     Arc::new(JsonObject::new()),
//! )
//! .with_meta(meta::direct());
//!
//! assert_eq!(meta::parse_exposure(&tool), Some(Exposure::DIRECT));
//!
//! tool.meta.as_mut().unwrap().0.insert("example/owner".into(), "driftcell".into());
//! let stripped = meta::strip_internal_meta(&tool);
//! let remaining = stripped.meta.as_ref().expect("application metadata survives");
//! assert!(!remaining.0.contains_key(meta::EXPOSURE_KEY));
//! assert_eq!(remaining.0.get("example/owner"), Some(&serde_json::json!("driftcell")));
//! ```
//!
//! The internal key is removed from direct tools before they are returned by the wrapped
//! server. See the [exposure guide](crate#controlling-tool-exposure) for the preset matrix and
//! precedence with builder overrides.

use rmcp::model::{JsonObject, MetaObject, Tool};
use serde_json::Value;

use crate::config::Exposure;

/// Metadata key stored in `Tool.meta` (`_meta`) to declare per-tool [`Exposure`].
pub const EXPOSURE_KEY: &str = "rmcp_codemode/exposure";

/// Creates a
/// [`MetaObject`](https://docs.rs/rmcp/3.13.0/rmcp/model/struct.MetaObject.html) containing an
/// [`Exposure`] object under [`EXPOSURE_KEY`].
///
/// The serialized shape is `_meta["rmcp_codemode/exposure"] = { direct, search, code_mode }`.
/// Prefer a named preset helper when one describes the desired behavior.
#[must_use]
pub fn exposure(exp: Exposure) -> MetaObject {
    let mut map = JsonObject::new();
    let val = serde_json::to_value(exp).expect("Exposure serialization is infallible");
    map.insert(EXPOSURE_KEY.to_string(), val);
    MetaObject(map)
}

/// Creates a [`MetaObject`](https://docs.rs/rmcp/3.13.0/rmcp/model/struct.MetaObject.html) marking a tool as [`Exposure::DIRECT`] (listed & directly callable).
#[must_use]
pub fn direct() -> MetaObject {
    exposure(Exposure::DIRECT)
}

/// Creates a [`MetaObject`](https://docs.rs/rmcp/3.13.0/rmcp/model/struct.MetaObject.html) marking a tool as [`Exposure::CODE_MODE_ONLY`].
#[must_use]
pub fn code_mode_only() -> MetaObject {
    exposure(Exposure::CODE_MODE_ONLY)
}

/// Creates a [`MetaObject`](https://docs.rs/rmcp/3.13.0/rmcp/model/struct.MetaObject.html) marking a tool as [`Exposure::ALL`] (direct + search + code_mode).
#[must_use]
pub fn all() -> MetaObject {
    exposure(Exposure::ALL)
}

/// Creates a [`MetaObject`](https://docs.rs/rmcp/3.13.0/rmcp/model/struct.MetaObject.html) marking a tool as [`Exposure::INTERNAL_CODE_ONLY`].
#[must_use]
pub fn internal_code_only() -> MetaObject {
    exposure(Exposure::INTERNAL_CODE_ONLY)
}

/// Creates a [`MetaObject`](https://docs.rs/rmcp/3.13.0/rmcp/model/struct.MetaObject.html) marking a tool as [`Exposure::HIDDEN`].
#[must_use]
pub fn hidden() -> MetaObject {
    exposure(Exposure::HIDDEN)
}

/// Extracts [`Exposure`] from `tool.meta` when [`EXPOSURE_KEY`] is present.
///
/// In addition to the serialized object, accepts `"direct"`, `"code_mode_only"`, `"all"`,
/// `"internal_code_only"`, and `"hidden"` shorthand strings. Unknown strings, malformed
/// objects, and missing metadata return `None`; catalog construction then applies the configured
/// default exposure. Parsing does not reject invalid flag combinations—explicit catalog
/// validation reports those.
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

/// Clones a tool and removes only the internal [`EXPOSURE_KEY`] metadata entry.
///
/// Other application metadata is preserved. If exposure was the only entry, `meta` becomes
/// `None`. The original tool is not modified.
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
