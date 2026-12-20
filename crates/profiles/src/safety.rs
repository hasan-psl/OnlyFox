//! Path safety, symlink-containment, deletion guards, and version-compatibility checks.

use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::error::{ProfileError, Result};
use crate::model::FirefoxVersion;

/// Result of classifying a symlink relative to an intended profile root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SymlinkClassification {
    /// Symlink resolves inside `allowed_root`.
    Internal(PathBuf),
    /// Symlink resolves outside `allowed_root` (MUST NOT be followed during traversal).
    EscapesRoot(PathBuf),
    /// Symlink target does not exist (dangling symlink, e.g., Firefox's `lock` file).
    Dangling(PathBuf),
    /// Symlink target could not be inspected.
    Unreadable(String),
}

/// Resolve a path recorded in `profiles.ini` safely.
///
/// Rejects empty paths, null bytes, and relative paths that contain `..`
/// traversal or escape `root`. If the resolved path already exists and is a
/// relative entry, canonical containment inside `root` is also verified.
pub fn resolve_profile_path(root: &Path, raw_path: &str, is_relative: bool) -> Result<PathBuf> {
    if raw_path.trim().is_empty() {
        return Err(ProfileError::UnsafePath {
            path: PathBuf::from(raw_path),
            reason: "profile path must not be empty".to_owned(),
        });
    }
    if raw_path.contains('\0') {
        return Err(ProfileError::UnsafePath {
            path: PathBuf::from(raw_path),
            reason: "profile path must not contain null bytes".to_owned(),
        });
    }

    let candidate = Path::new(raw_path);
    if !is_relative {
        if !candidate.is_absolute() {
            return Err(ProfileError::UnsafePath {
                path: candidate.to_path_buf(),
                reason: "non-relative profile path must be absolute".to_owned(),
            });
        }
        return Ok(candidate.to_path_buf());
    }

    if candidate.is_absolute() {
        return Err(ProfileError::UnsafePath {
            path: candidate.to_path_buf(),
            reason: "relative profile path must not start with '/'".to_owned(),
        });
    }

    for component in candidate.components() {
        if matches!(component, Component::ParentDir) {
            return Err(ProfileError::UnsafePath {
                path: candidate.to_path_buf(),
                reason: "relative profile path must not contain '..' traversal".to_owned(),
            });
        }
    }

    let joined = root.join(candidate);

    // If both root and target exist, verify canonical containment to catch symlink escapes.
    if root.exists() && joined.exists() {
        let canonical_root = fs::canonicalize(root)
            .map_err(|source| ProfileError::io("canonicalize profile root", root, source))?;
        let canonical_target = fs::canonicalize(&joined)
            .map_err(|source| ProfileError::io("canonicalize profile path", &joined, source))?;
        if !canonical_target.starts_with(&canonical_root) {
            return Err(ProfileError::UnsafePath {
                path: joined,
                reason: "relative profile path resolves outside the profile root (symlink escape)"
                    .to_owned(),
            });
        }
    }

    Ok(joined)
}

/// Inspect a symlink without recursing and classify whether its target stays
/// inside `allowed_root`.
pub fn classify_symlink(link_path: &Path, allowed_root: &Path) -> SymlinkClassification {
    let raw_target = match fs::read_link(link_path) {
        Ok(target) => target,
        Err(err) => return SymlinkClassification::Unreadable(err.to_string()),
    };

    let absolute_target = if raw_target.is_absolute() {
        raw_target.clone()
    } else {
        match link_path.parent() {
            Some(parent) => parent.join(&raw_target),
            None => return SymlinkClassification::Dangling(raw_target),
        }
    };

    let Ok(canonical_root) = fs::canonicalize(allowed_root) else {
        return SymlinkClassification::Unreadable("cannot canonicalize allowed root".to_owned());
    };

    match fs::canonicalize(&absolute_target) {
        Ok(canonical_target) => {
            if canonical_target.starts_with(&canonical_root) {
                SymlinkClassification::Internal(canonical_target)
            } else {
                SymlinkClassification::EscapesRoot(canonical_target)
            }
        }
        Err(_) => SymlinkClassification::Dangling(raw_target),
    }
}

/// Guard preventing accidental recursive deletion of `/`, `$HOME`, a profile root,
/// or any path outside an explicit profile root directory.
pub fn assert_safe_deletion_target(target: &Path, allowed_profile_roots: &[PathBuf]) -> Result<()> {
    if !target.is_absolute() {
        return Err(ProfileError::UnsafeDeletionTarget {
            path: target.to_path_buf(),
            reason: "deletion target must be an absolute path",
        });
    }

    if target.parent().is_none() {
        return Err(ProfileError::UnsafeDeletionTarget {
            path: target.to_path_buf(),
            reason: "cannot delete filesystem root",
        });
    }

    if target
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return Err(ProfileError::UnsafeDeletionTarget {
            path: target.to_path_buf(),
            reason: "deletion target must not contain '..' segments",
        });
    }

    let meta = fs::symlink_metadata(target)
        .map_err(|source| ProfileError::io("stat deletion target", target, source))?;
    if meta.file_type().is_symlink() {
        return Err(ProfileError::UnsafeDeletionTarget {
            path: target.to_path_buf(),
            reason: "refusing recursive deletion of a symbolic link",
        });
    }

    let canonical_target = fs::canonicalize(target)
        .map_err(|source| ProfileError::io("canonicalize deletion target", target, source))?;

    for root in allowed_profile_roots {
        let Ok(canonical_root) = fs::canonicalize(root) else {
            continue;
        };
        if canonical_target == canonical_root {
            return Err(ProfileError::UnsafeDeletionTarget {
                path: target.to_path_buf(),
                reason: "cannot delete the profile root directory itself",
            });
        }
        if canonical_target.starts_with(&canonical_root) {
            return Ok(());
        }
    }

    Err(ProfileError::UnsafeDeletionTarget {
        path: target.to_path_buf(),
        reason: "target is outside all configured Firefox profile roots",
    })
}

/// Compatibility warning produced when planning a cross-version profile move/migration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VersionCompatibilityWarning {
    /// Moving to an older Firefox version can trigger downgrade protection or data loss.
    Downgrade {
        /// Source profile's last recorded Firefox version.
        from: FirefoxVersion,
        /// Destination Firefox version.
        to: FirefoxVersion,
    },
    /// Moving across a major release boundary warrants a verified backup first.
    MajorUpgrade {
        /// Source profile's last recorded Firefox version.
        from: FirefoxVersion,
        /// Destination Firefox version.
        to: FirefoxVersion,
    },
    /// Source or target version is unknown, so compatibility could not be verified.
    UnknownVersion,
}

/// Compare source and destination Firefox versions and emit compatibility warnings.
pub fn check_version_compatibility(
    source_version: Option<&str>,
    target_version: Option<&str>,
) -> Vec<VersionCompatibilityWarning> {
    let mut warnings = Vec::new();
    let (Some(src_raw), Some(dst_raw)) = (source_version, target_version) else {
        warnings.push(VersionCompatibilityWarning::UnknownVersion);
        return warnings;
    };
    let (Some(from), Some(to)) = (
        FirefoxVersion::parse(src_raw),
        FirefoxVersion::parse(dst_raw),
    ) else {
        warnings.push(VersionCompatibilityWarning::UnknownVersion);
        return warnings;
    };

    if to < from {
        warnings.push(VersionCompatibilityWarning::Downgrade { from, to });
    } else if to.major > from.major {
        warnings.push(VersionCompatibilityWarning::MajorUpgrade { from, to });
    }

    warnings
}
