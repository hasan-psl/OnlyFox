//! Typed error hierarchy for `onlyfox-profiles`.

use std::io;
use std::path::PathBuf;

use thiserror::Error;

/// Convenience alias for fallible profile operations.
pub type Result<T> = std::result::Result<T, ProfileError>;

/// Strongly typed errors for profile discovery, inspection, and safety guards.
#[derive(Debug, Error)]
pub enum ProfileError {
    /// Filesystem I/O failure with explicit operation and path context.
    #[error("failed to {operation} at '{}': {source}", path.display())]
    Io {
        /// Short description of the attempted operation.
        operation: &'static str,
        /// Path associated with the failure.
        path: PathBuf,
        /// Underlying OS error.
        #[source]
        source: io::Error,
    },

    /// Malformed or unreadable Firefox INI metadata file.
    #[error("failed to parse INI file '{}': {message}", path.display())]
    IniParse {
        /// INI file path.
        path: PathBuf,
        /// Diagnostic description.
        message: String,
    },

    /// Path escaped the intended profile root or contained unsafe segments.
    #[error("unsafe profile path '{}': {reason}", path.display())]
    UnsafePath {
        /// Rejected path.
        path: PathBuf,
        /// Explanation of why the path is rejected.
        reason: String,
    },

    /// Target profile could not be found.
    #[error("profile '{0}' was not found")]
    ProfileNotFound(String),

    /// Operation refused because the profile appears to be actively in use.
    #[error("profile '{profile_id}' appears active ({reason}); close Firefox before modifying it")]
    ProfileActive {
        /// Profile identifier.
        profile_id: String,
        /// Lock evidence.
        reason: String,
    },

    /// Destructive operation refused without explicit confirmation matching the profile.
    #[error(
        "explicit confirmation required before performing '{operation}' on profile '{profile_id}'"
    )]
    ConfirmationRequired {
        /// Attempted operation name.
        operation: &'static str,
        /// Profile identifier.
        profile_id: String,
    },

    /// Destructive operation refused because no verified backup receipt was provided.
    #[error("verified backup required before performing '{operation}' on profile '{profile_id}'")]
    BackupRequired {
        /// Attempted operation name.
        operation: &'static str,
        /// Profile identifier.
        profile_id: String,
    },

    /// Target path is not a safe profile deletion target.
    #[error("refusing recursive deletion of '{}': {reason}", path.display())]
    UnsafeDeletionTarget {
        /// Rejected deletion path.
        path: PathBuf,
        /// Safety invariant violated.
        reason: &'static str,
    },

    /// Mutating operation is defined as a safe contract but not yet implemented.
    #[error("profile operation '{0}' is not implemented in this read-only milestone")]
    NotImplemented(&'static str),
}

impl ProfileError {
    /// Construct a contextual [`ProfileError::Io`].
    pub fn io(operation: &'static str, path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::Io {
            operation,
            path: path.into(),
            source,
        }
    }
}
