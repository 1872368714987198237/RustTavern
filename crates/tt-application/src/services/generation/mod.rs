//! Generation primitives: request building, stream parsing, the pure state
//! machine, reply persistence, cleanup rules and token calibration.

pub mod calibration;
pub mod cleanup;
pub mod machine;
pub mod persist;
pub mod request;
pub mod stream;

pub use machine::*;
pub use persist::{PersistError, PersistSettings};
pub use request::PreparedRequest;
pub use stream::{StreamError, WireFormat};

/// Reads a settings key at the top level or under `oai_settings`.
pub(crate) fn setting<'a>(document: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
    document.get(key).or_else(|| document.get("oai_settings").and_then(|nested| nested.get(key)))
}
