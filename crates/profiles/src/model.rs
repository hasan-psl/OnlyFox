//! Strongly typed models for Firefox profile discovery and read-only inspection.

use std::fmt;
use std::path::PathBuf;

use onlyfox_core::DiagnosticSeverity;

/// Deterministic identifier uniquely identifying a discovered profile entry.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProfileId(pub String);

impl fmt::Display for ProfileId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Origin category for a Firefox profile root directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProfileRootKind {
    /// Classic native location (`~/.mozilla/firefox`).
    NativeMozilla,
    /// XDG native location (`~/.config/mozilla/firefox`).
    NativeXdg,
    /// Snap package location (`~/snap/firefox/common/.mozilla/firefox`).
    Snap,
    /// Flatpak legacy location (`~/.var/app/org.mozilla.firefox/.mozilla/firefox`).
    FlatpakMozilla,
    /// Flatpak XDG location (`~/.var/app/org.mozilla.firefox/config/mozilla/firefox`).
    FlatpakXdg,
    /// Caller-supplied custom directory.
    Custom,
}

impl ProfileRootKind {
    /// Short lowercase identifier.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NativeMozilla => "native-mozilla",
            Self::NativeXdg => "native-xdg",
            Self::Snap => "snap",
            Self::FlatpakMozilla => "flatpak-mozilla",
            Self::FlatpakXdg => "flatpak-xdg",
            Self::Custom => "custom",
        }
    }
}

/// Profile root directory configured for discovery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileRoot {
    /// Root classification.
    pub kind: ProfileRootKind,
    /// Absolute or test directory path.
    pub path: PathBuf,
}

/// Runtime lock status of a Firefox profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileLockState {
    /// No active Firefox lock detected.
    NotLocked,
    /// Lock symlink points to a live process (or probable running instance).
    Active {
        /// Parsed PID from the lock symlink target, if available.
        pid: Option<u32>,
        /// Raw symlink target string (e.g., `"127.0.1.1:+37007"`).
        lock_target: String,
    },
    /// Lock symlink exists, but its referenced PID is no longer running.
    Stale {
        /// Parsed dead PID, if available.
        pid: Option<u32>,
        /// Raw symlink target string.
        lock_target: String,
    },
    /// Lock state could not be determined safely (e.g., permission denied).
    Unknown {
        /// Concise explanation.
        reason: String,
    },
}

impl ProfileLockState {
    /// Whether modifying this profile must be blocked as active or uncertain.
    pub fn blocks_mutation(&self) -> bool {
        matches!(self, Self::Active { .. } | Self::Unknown { .. })
    }
}

/// Raw lock artifacts observed inside a profile directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockInfo {
    /// Classified lock state.
    pub state: ProfileLockState,
    /// Raw target of the `lock` symlink (never followed), if present.
    pub lock_symlink_target: Option<String>,
    /// Whether `.parentlock` exists on disk (note: Firefox may leave it behind on exit).
    pub parentlock_present: bool,
}

/// Metadata parsed from `<profile>/compatibility.ini`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompatibilityMetadata {
    /// Firefox version prefix extracted from `LastVersion` (e.g., `"162.0.1"`).
    pub last_version: Option<String>,
    /// Build ID extracted from `LastVersion` or raw value.
    pub last_build_id: Option<String>,
    /// Raw `LastOSABI` string (e.g., `"Linux_x86_64-gcc3"`).
    pub last_os_abi: Option<String>,
    /// `LastPlatformDir` pointing to the Firefox install that last opened this profile.
    pub last_platform_dir: Option<PathBuf>,
    /// `LastAppDir` reported by Firefox.
    pub last_app_dir: Option<PathBuf>,
}

/// Origin of an installation-to-profile association.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AssociationSource {
    /// `[Install<HASH>]` section inside `profiles.ini`.
    ProfilesIniInstallSection,
    /// `[<HASH>]` section inside `installs.ini`.
    InstallsIni,
    /// `LastPlatformDir` recorded in `compatibility.ini`.
    CompatibilityIni,
}

/// Non-exclusive association between a Firefox installation and a profile.
///
/// Multiple installations may reference the same profile directory; OnlyFox
/// never assumes exclusive 1:1 ownership.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallationAssociation {
    /// Firefox installation directory hash (e.g., `"4F96D1932A9F858E"`), if known.
    pub install_hash: Option<String>,
    /// Whether this profile is the default profile for the associated install hash.
    pub is_install_default: bool,
    /// Whether Firefox marked the association `Locked=1`.
    pub locked: bool,
    /// Last Firefox platform directory that opened this profile, if known.
    pub last_platform_dir: Option<PathBuf>,
    /// Where this association was discovered.
    pub source: AssociationSource,
}

/// Storage usage computed strictly inside a profile directory without following symlinks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StorageUsage {
    /// Total bytes across accessible regular files within the profile.
    pub total_bytes: u64,
    /// Number of regular files counted.
    pub file_count: u64,
    /// Number of subdirectories traversed.
    pub dir_count: u64,
    /// Total symbolic links encountered (never followed into recursion).
    pub symlink_count: u64,
    /// Symbolic links whose target pointed outside the profile directory.
    pub skipped_external_symlinks: u64,
    /// Entries that could not be read due to permissions or I/O errors.
    pub inaccessible_entries: u64,
    /// `true` if any entry was skipped, unreadable, or truncated by depth limit.
    pub partial: bool,
}

/// Structured diagnostic message attached to a profile or discovery report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileDiagnostic {
    /// Stable machine-readable code.
    pub code: &'static str,
    /// Severity level.
    pub severity: DiagnosticSeverity,
    /// Human-readable message.
    pub message: String,
}

impl ProfileDiagnostic {
    /// Construct an informational diagnostic.
    pub fn info(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            severity: DiagnosticSeverity::Info,
            message: message.into(),
        }
    }

    /// Construct a warning diagnostic.
    pub fn warning(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            severity: DiagnosticSeverity::Warning,
            message: message.into(),
        }
    }

    /// Construct an error diagnostic.
    pub fn error(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            severity: DiagnosticSeverity::Error,
            message: message.into(),
        }
    }
}

/// Complete read-only inspection record for a single discovered Firefox profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileMetadata {
    /// Deterministic identifier.
    pub id: ProfileId,
    /// Profile display name (from `profiles.ini` or directory name if unregistered).
    pub name: String,
    /// Resolved profile directory path.
    pub path: PathBuf,
    /// Root classification where this profile was discovered.
    pub root_kind: ProfileRootKind,
    /// Whether this profile is listed in `profiles.ini`.
    pub registered_in_ini: bool,
    /// Legacy `Default=1` flag from `[ProfileN]` in `profiles.ini`.
    pub is_legacy_default: bool,
    /// Whether this profile is the default for at least one associated installation.
    pub is_default: bool,
    /// Optional `StoreID` used by modern Firefox profile groups.
    pub store_id: Option<String>,
    /// Optional `ShowSelector` flag from `profiles.ini`.
    pub show_selector: Option<bool>,
    /// Whether the profile directory currently exists.
    pub exists: bool,
    /// Whether the profile directory is readable by the current user.
    pub accessible: bool,
    /// Unix permission mode bits (e.g., `0o700`), if readable.
    pub permissions_mode: Option<u32>,
    /// Lock and in-use status.
    pub lock: LockInfo,
    /// Parsed `compatibility.ini` metadata, if available.
    pub compatibility: Option<CompatibilityMetadata>,
    /// Non-exclusive installation associations.
    pub associations: Vec<InstallationAssociation>,
    /// Computed storage usage, if the profile directory is accessible.
    pub storage: Option<StorageUsage>,
    /// Diagnostics explaining missing files, unsafe symlinks, or permissions issues.
    pub diagnostics: Vec<ProfileDiagnostic>,
}

/// Status of a scanned [`ProfileRoot`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootScanStatus {
    /// Root classification.
    pub kind: ProfileRootKind,
    /// Root path.
    pub path: PathBuf,
    /// Whether the root directory exists on disk.
    pub exists: bool,
    /// Whether `profiles.ini` was found and readable.
    pub has_profiles_ini: bool,
    /// Number of profiles discovered under this root.
    pub profile_count: usize,
}

/// Complete report returned by [`crate::ProfileDiscoverer::discover`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProfileDiscoveryReport {
    /// All discovered profiles across scanned roots.
    pub profiles: Vec<ProfileMetadata>,
    /// Per-root scan summary.
    pub roots_scanned: Vec<RootScanStatus>,
    /// Root-level diagnostics (missing/unreadable INI files, invalid paths).
    pub diagnostics: Vec<ProfileDiagnostic>,
}

/// Parsed numeric Firefox release version for compatibility comparisons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FirefoxVersion {
    /// Major release number (e.g., `162`).
    pub major: u32,
    /// Minor release number (e.g., `0`).
    pub minor: u32,
    /// Patch release number (e.g., `1`).
    pub patch: u32,
}

impl FirefoxVersion {
    /// Parse the leading `major[.minor[.patch]]` numeric components of a Firefox version.
    pub fn parse(raw: &str) -> Option<Self> {
        let cleaned = raw.trim().split(['_', '-', '~', ' ']).next()?;
        let mut parts = cleaned.split('.');
        let major_str = take_digits(parts.next()?)?;
        let major = major_str.parse::<u32>().ok()?;
        let minor = parts
            .next()
            .and_then(take_digits)
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);
        let patch = parts
            .next()
            .and_then(take_digits)
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);
        Some(Self {
            major,
            minor,
            patch,
        })
    }
}

fn take_digits(s: &str) -> Option<&str> {
    let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    (end > 0).then_some(&s[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_firefox_versions_for_comparison() {
        assert_eq!(
            FirefoxVersion::parse("162.0.1"),
            Some(FirefoxVersion {
                major: 162,
                minor: 0,
                patch: 1
            })
        );
        assert_eq!(
            FirefoxVersion::parse("140.2.0esr"),
            Some(FirefoxVersion {
                major: 140,
                minor: 2,
                patch: 0
            })
        );
        assert_eq!(
            FirefoxVersion::parse("164.0a1_20261218"),
            Some(FirefoxVersion {
                major: 164,
                minor: 0,
                patch: 0
            })
        );
        assert!(FirefoxVersion::parse("unknown").is_none());
    }
}
