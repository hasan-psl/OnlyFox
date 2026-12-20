//! Consistent typed error hierarchy for `onlyfox-core`.
//!
//! Error-handling conventions across OnlyFox:
//! - Library crates define strongly typed error enums with `thiserror` (never `String` errors).
//! - I/O failures carry the failing operation and path context.
//! - Errors are never silently ignored; `unwrap`/`expect` are warned against by workspace lints.
//! - Cross-boundary layers (IPC, UI) map errors explicitly rather than exposing raw internals.

use std::io;
use std::path::PathBuf;

use thiserror::Error;

/// Convenience alias for fallible operations returning [`CoreError`].
pub type Result<T> = std::result::Result<T, CoreError>;

/// Top-level error type for core OnlyFox operations.
#[derive(Debug, Error)]
pub enum CoreError {
    /// Failed to resolve or prepare a configuration, state, cache, or data directory.
    #[error(transparent)]
    Path(#[from] PathError),

    /// Structured subprocess execution error.
    #[error(transparent)]
    Exec(#[from] ExecError),

    /// Package or source backend error.
    #[error(transparent)]
    Backend(#[from] BackendError),

    /// Filesystem I/O failure with explicit operation and path context.
    #[error("failed to {operation} at '{}': {source}", path.display())]
    Io {
        /// Short description of the attempted operation (e.g., `"create directory"`).
        operation: &'static str,
        /// Target filesystem path associated with the failure.
        path: PathBuf,
        /// Underlying OS I/O error.
        #[source]
        source: io::Error,
    },
}

impl CoreError {
    /// Construct a contextual [`CoreError::Io`] value.
    pub fn io(operation: &'static str, path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::Io {
            operation,
            path: path.into(),
            source,
        }
    }
}

/// Errors encountered while resolving OnlyFox configuration or data directories.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum PathError {
    /// `HOME` is missing, empty, or not an absolute path when required as a fallback.
    #[error("HOME environment variable is missing, empty, or not an absolute path")]
    MissingHome,
}

/// Errors produced by shell-free subprocess execution.
#[derive(Debug, Error)]
pub enum ExecError {
    /// The requested executable was not found on disk or in `PATH`.
    #[error("program '{}' not found", program.display())]
    NotFound {
        /// Program name or path.
        program: PathBuf,
    },

    /// Spawning or reading output from the subprocess failed.
    #[error("failed to execute '{}': {source}", program.display())]
    Spawn {
        /// Program name or path.
        program: PathBuf,
        /// Underlying OS I/O error.
        #[source]
        source: io::Error,
    },
}

/// Errors returned by package-source or detection backends.
#[derive(Debug, Error)]
pub enum BackendError {
    /// Required tool/backend is unavailable on this host.
    #[error("backend '{backend}' is unavailable: {reason}")]
    Unavailable {
        /// Backend identifier (e.g., `"apt"`, `"snap"`, `"flatpak"`).
        backend: &'static str,
        /// Short reason.
        reason: String,
    },

    /// Subprocess execution failed while querying the backend.
    #[error("backend '{backend}' execution error: {source}")]
    Exec {
        /// Backend identifier.
        backend: &'static str,
        /// Underlying execution error.
        #[source]
        source: ExecError,
    },

    /// Structured command output or metadata file could not be parsed.
    #[error("backend '{backend}' failed to parse {context}: {message}")]
    Parse {
        /// Backend identifier.
        backend: &'static str,
        /// File or command context.
        context: &'static str,
        /// Concise diagnostic message.
        message: String,
    },

    /// Filesystem read failed while inspecting backend state.
    #[error("backend '{backend}' I/O failure at '{}': {source}", path.display())]
    Io {
        /// Backend identifier.
        backend: &'static str,
        /// Target path.
        path: PathBuf,
        /// Underlying OS error.
        #[source]
        source: io::Error,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn io_error_formats_operation_and_path() {
        let err = CoreError::io(
            "create directory",
            "/tmp/onlyfox-test-dir",
            io::Error::new(io::ErrorKind::PermissionDenied, "permission denied"),
        );
        let msg = err.to_string();
        assert!(msg.contains("create directory"));
        assert!(msg.contains("/tmp/onlyfox-test-dir"));
        assert!(msg.contains("permission denied"));
    }
}
