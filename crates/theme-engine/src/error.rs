//! Typed error hierarchy for `onlyfox-theme-engine`.

use std::io;
use std::path::PathBuf;

use thiserror::Error;

/// Convenience result alias for theme-engine operations.
pub type Result<T> = std::result::Result<T, ThemeError>;

/// Errors produced during theme discovery, parsing, validation, loading,
/// resource access, or persistence.
#[derive(Debug, Error)]
pub enum ThemeError {
    /// Filesystem I/O failure with operation and path context.
    #[error("failed to {operation} at '{}': {source}", path.display())]
    Io {
        /// Short description of the attempted operation.
        operation: &'static str,
        /// Target filesystem path.
        path: PathBuf,
        /// Underlying OS error.
        #[source]
        source: io::Error,
    },

    /// Theme manifest TOML failed to parse or deserialize.
    #[error("failed to parse theme manifest '{}': {message}", source_name)]
    Parse {
        /// Label or path identifying the manifest source.
        source_name: String,
        /// Structured parse diagnostic message.
        message: String,
    },

    /// Theme manifest failed semantic or security validation.
    #[error("theme '{theme_id}' failed validation with {error_count} error(s): {summary}")]
    Validation {
        /// Identifier of the rejected theme (or `<unknown>` if missing).
        theme_id: String,
        /// Number of fatal validation errors.
        error_count: usize,
        /// Concise summary of the validation errors.
        summary: String,
    },

    /// Theme schema or engine API version is incompatible with this build.
    #[error("theme '{theme_id}' is incompatible: {reason}")]
    Incompatible {
        /// Theme identifier.
        theme_id: String,
        /// Human-readable compatibility mismatch description.
        reason: String,
    },

    /// Requested theme ID is not present in the discovered catalog.
    #[error("theme '{0}' was not found")]
    NotFound(String),

    /// A theme resource path attempted to escape the theme root or was invalid.
    #[error("unsafe resource path '{path}': {reason}")]
    UnsafeResourcePath {
        /// Offending relative path string.
        path: String,
        /// Why the path was rejected.
        reason: &'static str,
    },

    /// A declared resource file does not exist.
    #[error("missing resource '{resource}' in theme '{theme_id}'")]
    ResourceMissing {
        /// Theme identifier.
        theme_id: String,
        /// Declared relative resource path.
        resource: String,
    },

    /// A theme resource exceeds the configured size ceiling.
    #[error("resource '{resource}' ({size_bytes} bytes) exceeds limit of {limit_bytes} bytes")]
    ResourceTooLarge {
        /// Declared relative resource path.
        resource: String,
        /// Observed size in bytes.
        size_bytes: u64,
        /// Allowed maximum size in bytes.
        limit_bytes: u64,
    },

    /// Failed to read or write persisted theme selection state.
    #[error("failed to persist theme selection at '{}': {message}", path.display())]
    Persistence {
        /// Target persistence file path.
        path: PathBuf,
        /// Description of the failure.
        message: String,
    },

    /// Even the fallback theme could not be loaded.
    #[error("failed to activate both requested theme and fallback theme: {0}")]
    FallbackFailed(String),
}

impl ThemeError {
    /// Construct a contextual [`ThemeError::Io`].
    pub fn io(operation: &'static str, path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::Io {
            operation,
            path: path.into(),
            source,
        }
    }
}
