//! Typed error hierarchy for `onlyfox-renderer`.

use thiserror::Error;

/// Convenience result alias for renderer operations.
pub type Result<T> = std::result::Result<T, RenderError>;

/// Errors produced while compiling or preparing theme render outputs.
#[derive(Debug, Error)]
pub enum RenderError {
    /// Target backend rejected an invalid or non-finite style parameter.
    #[error("invalid render parameter '{field}': {message}")]
    InvalidParameter {
        /// Parameter name.
        field: &'static str,
        /// Explanation.
        message: String,
    },

    /// Rendering backend does not support a mandatory requirement.
    #[error("backend '{backend}' cannot satisfy required capability '{capability}'")]
    UnsupportedCapability {
        /// Backend name.
        backend: &'static str,
        /// Missing capability label.
        capability: &'static str,
    },
}
