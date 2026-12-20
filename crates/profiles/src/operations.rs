//! Safe, unprivileged contracts for future profile lifecycle operations.
//!
//! No destructive or mutating operations are executed in this milestone.
//! All preconditions (active-lock refusal, explicit confirmation, verified
//! backup requirement, deletion boundary checks, and version-compatibility
//! warnings) are modeled and enforced by type and helper functions now.

use std::path::PathBuf;

use crate::error::{ProfileError, Result};
use crate::model::{ProfileId, ProfileMetadata};
use crate::safety::{
    VersionCompatibilityWarning, assert_safe_deletion_target, check_version_compatibility,
};

/// Explicit confirmation token required before any destructive profile action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmationToken {
    /// Confirmed profile ID.
    pub profile_id: ProfileId,
    /// Exact confirmed profile path.
    pub profile_path: PathBuf,
}

impl ConfirmationToken {
    /// Verify this token matches the target profile exactly.
    pub fn matches(&self, profile: &ProfileMetadata) -> bool {
        self.profile_id == profile.id && self.profile_path == profile.path
    }
}

/// Receipt proving a backup archive was created and verified before mutation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupReceipt {
    /// Profile backed up.
    pub profile_id: ProfileId,
    /// Destination archive file path.
    pub archive_path: PathBuf,
    /// Hex SHA-256 digest of the archive.
    pub sha256_hex: String,
    /// Whether archive integrity verification succeeded.
    pub verified: bool,
    /// Whether original Unix permissions/metadata were recorded.
    pub metadata_preserved: bool,
}

/// Request to create an integrity-checked backup archive of a profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupRequest {
    /// Profile to back up.
    pub profile_id: ProfileId,
    /// Destination directory or archive file.
    pub destination: PathBuf,
    /// Preserve Unix permissions and timestamps.
    pub preserve_metadata: bool,
}

/// Request to restore a profile from a verified backup archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreRequest {
    /// Verified backup receipt.
    pub backup: BackupReceipt,
    /// Target directory inside a user-owned profile root.
    pub destination_dir: PathBuf,
    /// Explicit user confirmation token.
    pub confirmation: ConfirmationToken,
}

/// Request to copy a profile non-destructively.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyRequest {
    /// Source profile ID.
    pub source_profile_id: ProfileId,
    /// New profile display name.
    pub target_name: String,
    /// Destination profile directory.
    pub destination_dir: PathBuf,
    /// Preserve Unix permissions and metadata.
    pub preserve_metadata: bool,
}

/// Request to move a profile directory to a new location.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveRequest {
    /// Source profile ID.
    pub source_profile_id: ProfileId,
    /// Destination profile directory.
    pub destination_dir: PathBuf,
    /// Verified backup created prior to moving.
    pub backup: BackupReceipt,
    /// Explicit user confirmation.
    pub confirmation: ConfirmationToken,
}

/// Request to delete a profile directory permanently.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteRequest {
    /// Target profile ID.
    pub profile_id: ProfileId,
    /// Explicit confirmation token matching the profile ID and exact path.
    pub confirmation: ConfirmationToken,
    /// Verified backup created prior to deletion.
    pub backup: BackupReceipt,
    /// Allowed profile roots bounding recursive deletion safety.
    pub allowed_roots: Vec<PathBuf>,
}

/// Request to migrate a profile (copy-first) to another Firefox installation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationRequest {
    /// Source profile ID.
    pub source_profile_id: ProfileId,
    /// Target profile root directory (e.g., Flatpak or Snap root).
    pub target_root: PathBuf,
    /// Target Firefox version string, if known (used for downgrade/upgrade warnings).
    pub target_firefox_version: Option<String>,
    /// Verified backup created prior to migration.
    pub backup: BackupReceipt,
    /// Keep original profile untouched (always defaults to `true`).
    pub copy_first: bool,
}

/// Summary of safety checks evaluated before any future profile mutation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PreconditionReport {
    /// Non-fatal compatibility warnings (e.g., downgrade or major upgrade).
    pub compatibility_warnings: Vec<VersionCompatibilityWarning>,
}

/// Validate safety preconditions for a future **move** or **migration** operation.
pub fn validate_migration_preconditions(
    profile: &ProfileMetadata,
    backup: &BackupReceipt,
    target_firefox_version: Option<&str>,
) -> Result<PreconditionReport> {
    if profile.lock.state.blocks_mutation() {
        return Err(ProfileError::ProfileActive {
            profile_id: profile.id.0.clone(),
            reason: format!("{:?}", profile.lock.state),
        });
    }
    if !backup.verified || backup.profile_id != profile.id {
        return Err(ProfileError::BackupRequired {
            operation: "migrate",
            profile_id: profile.id.0.clone(),
        });
    }
    let source_version = profile
        .compatibility
        .as_ref()
        .and_then(|c| c.last_version.as_deref());
    let compatibility_warnings =
        check_version_compatibility(source_version, target_firefox_version);
    Ok(PreconditionReport {
        compatibility_warnings,
    })
}

/// Validate all safety preconditions for a future **delete** operation.
pub fn validate_delete_preconditions(profile: &ProfileMetadata, req: &DeleteRequest) -> Result<()> {
    if profile.lock.state.blocks_mutation() {
        return Err(ProfileError::ProfileActive {
            profile_id: profile.id.0.clone(),
            reason: format!("{:?}", profile.lock.state),
        });
    }
    if !req.confirmation.matches(profile) {
        return Err(ProfileError::ConfirmationRequired {
            operation: "delete",
            profile_id: profile.id.0.clone(),
        });
    }
    if !req.backup.verified || req.backup.profile_id != profile.id {
        return Err(ProfileError::BackupRequired {
            operation: "delete",
            profile_id: profile.id.0.clone(),
        });
    }
    assert_safe_deletion_target(&profile.path, &req.allowed_roots)?;
    Ok(())
}

/// Safe trait defining future unprivileged profile lifecycle operations.
pub trait ProfileOperations: Send + Sync {
    /// Create a checksummed backup archive.
    fn backup(&self, req: &BackupRequest) -> Result<BackupReceipt>;
    /// Restore a verified backup archive.
    fn restore(&self, req: &RestoreRequest) -> Result<()>;
    /// Copy a profile non-destructively.
    fn copy(&self, req: &CopyRequest) -> Result<ProfileId>;
    /// Move a profile after backup verification and confirmation.
    fn move_profile(&self, req: &MoveRequest) -> Result<()>;
    /// Delete a profile after lock check, backup verification, confirmation, and boundary check.
    fn delete(&self, req: &DeleteRequest) -> Result<()>;
    /// Migrate a profile between Firefox installations (copy-first).
    fn migrate(&self, req: &MigrationRequest) -> Result<PreconditionReport>;
}

/// Read-only implementation explicitly refusing mutating operations during this milestone.
#[derive(Debug, Default, Clone, Copy)]
pub struct ReadOnlyProfileOperations;

impl ProfileOperations for ReadOnlyProfileOperations {
    fn backup(&self, _req: &BackupRequest) -> Result<BackupReceipt> {
        Err(ProfileError::NotImplemented("backup"))
    }

    fn restore(&self, _req: &RestoreRequest) -> Result<()> {
        Err(ProfileError::NotImplemented("restore"))
    }

    fn copy(&self, _req: &CopyRequest) -> Result<ProfileId> {
        Err(ProfileError::NotImplemented("copy"))
    }

    fn move_profile(&self, _req: &MoveRequest) -> Result<()> {
        Err(ProfileError::NotImplemented("move"))
    }

    fn delete(&self, _req: &DeleteRequest) -> Result<()> {
        Err(ProfileError::NotImplemented("delete"))
    }

    fn migrate(&self, _req: &MigrationRequest) -> Result<PreconditionReport> {
        Err(ProfileError::NotImplemented("migrate"))
    }
}
