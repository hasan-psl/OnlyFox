//! Unprivileged Firefox profile discovery, read-only inspection, and safe
//! contracts for future lifecycle operations (backup, restore, copy, move,
//! delete, and cross-installation migration).
//!
//! Runs strictly under normal user permissions inside the desktop application;
//! never requires `onlyfox-daemon` or root privileges.

pub mod discovery;
pub mod error;
pub mod ini;
pub mod inspect;
pub mod model;
pub mod operations;
pub mod safety;

pub use discovery::ProfileDiscoverer;
pub use error::{ProfileError, Result};
pub use ini::{
    IniDocument, IniInstallEntry, IniProfileEntry, ProfilesIni, parse_compatibility_ini,
    parse_installs_ini, parse_profiles_ini,
};
pub use inspect::{
    DEFAULT_MAX_STORAGE_DEPTH, calculate_storage_usage, inspect_lock, inspect_permissions,
    parse_lock_pid,
};
pub use model::{
    AssociationSource, CompatibilityMetadata, FirefoxVersion, InstallationAssociation, LockInfo,
    ProfileDiagnostic, ProfileDiscoveryReport, ProfileId, ProfileLockState, ProfileMetadata,
    ProfileRoot, ProfileRootKind, RootScanStatus, StorageUsage,
};
pub use operations::{
    BackupReceipt, BackupRequest, ConfirmationToken, CopyRequest, DeleteRequest, MigrationRequest,
    MoveRequest, PreconditionReport, ProfileOperations, ReadOnlyProfileOperations, RestoreRequest,
    validate_delete_preconditions, validate_migration_preconditions,
};
pub use safety::{
    SymlinkClassification, VersionCompatibilityWarning, assert_safe_deletion_target,
    check_version_compatibility, classify_symlink, resolve_profile_path,
};
