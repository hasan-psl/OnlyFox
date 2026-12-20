//! Versioned, allow-listed wire DTOs exchanged over system D-Bus.
//!
//! No arbitrary command strings, file paths, repository URLs, or package names
//! appear anywhere in these types.

use serde::{Deserialize, Serialize};
use zbus::zvariant::Type;

/// Approved Firefox release channels for APT package operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum ChannelDto {
    /// Standard Firefox release (`firefox`).
    Release,
    /// Extended Support Release (`firefox-esr`).
    Esr,
    /// Beta channel (`firefox-beta`).
    Beta,
    /// Nightly channel (`firefox-nightly`).
    Nightly,
}

impl ChannelDto {
    /// Convert from string representation received over D-Bus.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "release" | "stable" => Some(Self::Release),
            "esr" => Some(Self::Esr),
            "beta" => Some(Self::Beta),
            "nightly" => Some(Self::Nightly),
            _ => None,
        }
    }

    /// Canonical wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Release => "release",
            Self::Esr => "esr",
            Self::Beta => "beta",
            Self::Nightly => "nightly",
        }
    }
}

/// Approved APT package-source preference policies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SourcePreferenceDto {
    /// Pin Mozilla APT packages above Ubuntu transitional wrappers.
    PreferMozillaApt,
    /// Remove OnlyFox pinning overrides and follow distribution defaults.
    PreferDistroDefault,
    /// Remove OnlyFox pinning rules without forcing a preference.
    NoPreference,
}

impl SourcePreferenceDto {
    /// Parse a canonical wire preference string.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "prefer_mozilla_apt" => Some(Self::PreferMozillaApt),
            "prefer_distro_default" => Some(Self::PreferDistroDefault),
            "no_preference" => Some(Self::NoPreference),
            _ => None,
        }
    }

    /// Canonical wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PreferMozillaApt => "prefer_mozilla_apt",
            Self::PreferDistroDefault => "prefer_distro_default",
            Self::NoPreference => "no_preference",
        }
    }
}

/// Service identity, protocol version, and capability metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ServiceInfoDto {
    /// Daemon semantic version.
    pub service_version: String,
    /// Wire protocol version (`IPC_PROTOCOL_VERSION`).
    pub protocol_version: u32,
    /// Supported capability labels (e.g., `"mozilla-apt"`, `"apt-packages"`).
    pub capabilities: Vec<String>,
    /// Allow-listed Debian architectures accepted for Mozilla repo setup.
    pub allowed_architectures: Vec<String>,
}

/// Read-only verification status of Mozilla APT configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct RepositoryStatusDto {
    /// Whether an approved Mozilla APT source entry is configured.
    pub repo_configured: bool,
    /// Active source file path, or empty string if absent.
    pub source_file: String,
    /// Whether the Mozilla signing key file is present and valid.
    pub signing_key_valid: bool,
    /// Signing key path, or empty string if absent.
    pub signing_key_path: String,
    /// Whether an APT pinning preference file is present.
    pub preference_configured: bool,
    /// Active preference file path, or empty string if absent.
    pub preference_file: String,
    /// Informational or warning notes.
    pub notes: Vec<String>,
}

/// Outcome classification returned by mutating system operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum OpStatusDto {
    /// Operation completed successfully.
    Succeeded,
    /// Operation failed after authorization.
    Failed,
    /// Operation timed out or was cancelled.
    Interrupted,
    /// Operation is not supported on this system/backend.
    Unsupported,
}

/// Structured result returned by approved privileged daemon methods.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct OpReportDto {
    /// Short operation name (e.g., `"add_mozilla_repository"`).
    pub operation: String,
    /// Structured status classification.
    pub status: OpStatusDto,
    /// Concise summary message safe for display in the UI.
    pub summary: String,
    /// Approved filesystem paths created, updated, or removed.
    pub touched_paths: Vec<String>,
}
