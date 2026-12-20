//! Unified Firefox installation data model.
//!
//! **Design invariant:** [`FirefoxChannel`] and [`InstallSource`] are strictly
//! separate concepts. For example, Firefox Nightly installed via APT has
//! `source: InstallSource::Apt` and `channel: FirefoxChannel::Nightly`.

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;

/// Stable identifier uniquely describing a detected Firefox installation.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InstallationId(pub String);

impl fmt::Display for InstallationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Release channel of a Firefox installation (independent of package source).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FirefoxChannel {
    /// Standard Firefox release channel.
    Stable,
    /// Extended Support Release channel.
    Esr,
    /// Beta / Developer pre-release channel.
    Beta,
    /// Nightly development channel.
    Nightly,
    /// Channel could not be determined reliably.
    #[default]
    Unknown,
}

impl FirefoxChannel {
    /// Short lowercase identifier.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Esr => "esr",
            Self::Beta => "beta",
            Self::Nightly => "nightly",
            Self::Unknown => "unknown",
        }
    }

    /// Infer channel from structured `application.ini` metadata, package name, or version.
    pub fn infer(
        source_repo: Option<&str>,
        remoting_name: Option<&str>,
        package_id: Option<&str>,
        version: Option<&str>,
    ) -> Self {
        if let Some(repo) = source_repo {
            let r = repo.to_ascii_lowercase();
            if r.contains("mozilla-central") {
                return Self::Nightly;
            }
            if r.contains("mozilla-beta") {
                return Self::Beta;
            }
            if r.contains("mozilla-esr") {
                return Self::Esr;
            }
            if r.contains("mozilla-release") {
                return Self::Stable;
            }
        }

        for hint in [remoting_name, package_id].into_iter().flatten() {
            let h = hint.to_ascii_lowercase();
            if h.contains("nightly") {
                return Self::Nightly;
            }
            if h.contains("beta") {
                return Self::Beta;
            }
            if h.contains("esr") {
                return Self::Esr;
            }
        }

        if let Some(ver) = version {
            let v = ver.to_ascii_lowercase();
            if v.contains("a1") || v.contains("a2") {
                return Self::Nightly;
            }
            if v.contains('b') && !v.contains("build") {
                return Self::Beta;
            }
            if v.contains("esr") {
                return Self::Esr;
            }
        }

        if remoting_name.is_some_and(|n| n.eq_ignore_ascii_case("firefox"))
            || package_id.is_some_and(|p| p == "firefox" || p == "org.mozilla.firefox")
        {
            return Self::Stable;
        }

        Self::Unknown
    }
}

/// Package source / distribution format (independent of [`FirefoxChannel`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum InstallSource {
    /// Native Debian/Ubuntu APT package.
    Apt,
    /// Snap package managed by `snapd`.
    Snap,
    /// Flatpak application managed by `flatpak`.
    Flatpak,
    /// Standalone AppImage bundle.
    AppImage,
}

impl InstallSource {
    /// Short lowercase identifier.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Apt => "apt",
            Self::Snap => "snap",
            Self::Flatpak => "flatpak",
            Self::AppImage => "appimage",
        }
    }
}

/// Who owns and manages files for an installation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackageOwnership {
    /// Owned by a system or user package manager.
    PackageManager {
        /// Manager name (e.g., `"dpkg/apt"`, `"snapd"`, `"flatpak"`).
        manager: String,
        /// Optional origin/remote (e.g., `"packages.mozilla.org"`, `"flathub"`, `"ubuntu"`).
        origin: Option<String>,
        /// Optional installation scope (e.g., `"system"`, `"user"`).
        scope: Option<String>,
        /// If this package is a transitional wrapper pointing to another source (e.g., `"snap"`).
        transitional_to: Option<InstallSource>,
    },
    /// User-managed standalone file (e.g., AppImage).
    UserManaged,
    /// Ownership could not be confirmed.
    Unknown,
}

/// Mechanism responsible for delivering updates to this installation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UpdateMechanism {
    /// Updates delivered via APT (`apt` / unattended-upgrades).
    Apt,
    /// Updates delivered automatically by `snapd`.
    Snapd,
    /// Updates delivered via `flatpak update`.
    Flatpak,
    /// Manual replacement or AppImage-integrated updater.
    ManualOrAppImageUpdater,
    /// Unknown update mechanism.
    Unknown,
}

/// Overall detected health of an installation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InstallationHealth {
    /// Metadata and executable are present and consistent.
    Healthy,
    /// Usable, but has warnings (e.g., transitional wrapper, non-executable AppImage, shadowed binary).
    Warning,
    /// Missing executable, broken package state, or unreadable metadata.
    Broken,
    /// Insufficient information to assess health.
    Unknown,
}

/// Confidence level in the accuracy/completeness of a detected record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DetectionConfidence {
    /// Limited inference from partial clues (e.g., filename only).
    Low,
    /// Partial structured metadata (e.g., missing `application.ini` or unverified origin).
    Medium,
    /// Backed by authoritative structured metadata (e.g., `dpkg-query` + `application.ini`, `flatpak`, `snap.yaml`).
    High,
}

/// Severity of a detection diagnostic entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiagnosticSeverity {
    /// Informational note.
    Info,
    /// Non-fatal anomaly or incomplete metadata.
    Warning,
    /// Broken state or failed probe.
    Error,
}

/// Structured diagnostic attached to an installation or detection report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectionDiagnostic {
    /// Stable machine-readable code (e.g., `"apt.transitional_snap_wrapper"`).
    pub code: &'static str,
    /// Severity level.
    pub severity: DiagnosticSeverity,
    /// Human-readable explanation.
    pub message: String,
}

impl DetectionDiagnostic {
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

/// Unified representation of a single discovered Firefox installation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installation {
    /// Deterministic unique identifier.
    pub id: InstallationId,
    /// Detected Firefox version string, if known.
    pub version: Option<String>,
    /// Release channel (separate from `source`).
    pub channel: FirefoxChannel,
    /// Distribution/package source (separate from `channel`).
    pub source: InstallSource,
    /// Package or app identifier (e.g., `firefox-nightly`, `org.mozilla.firefox`).
    pub package_id: Option<String>,
    /// Main executable path, if located.
    pub executable_path: Option<PathBuf>,
    /// Installation root directory or AppImage file path.
    pub install_location: Option<PathBuf>,
    /// Package manager or user ownership details.
    pub ownership: PackageOwnership,
    /// Target CPU architecture (e.g., `amd64`, `x86_64`, `arm64`).
    pub architecture: Option<String>,
    /// Mechanism delivering updates.
    pub update_mechanism: UpdateMechanism,
    /// Health assessment.
    pub health: InstallationHealth,
    /// Confidence in the completeness of this entry.
    pub confidence: DetectionConfidence,
    /// Whether the default `firefox` command resolves to this installation.
    pub is_default_command: bool,
    /// Diagnostics explaining caveats, missing metadata, or conflicts.
    pub diagnostics: Vec<DetectionDiagnostic>,
}

/// Structured fields extracted from Mozilla's `application.ini` metadata file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ApplicationIni {
    /// `[App] Version`.
    pub version: Option<String>,
    /// `[App] RemotingName`.
    pub remoting_name: Option<String>,
    /// `[App] SourceRepository`.
    pub source_repository: Option<String>,
    /// `[App] BuildID`.
    pub build_id: Option<String>,
    /// `[App] Vendor`.
    pub vendor: Option<String>,
}

impl ApplicationIni {
    /// Parse key-value pairs from the `[App]` section of `application.ini`.
    pub fn parse(content: &str) -> Self {
        let mut in_app = false;
        let mut map: BTreeMap<String, String> = BTreeMap::new();

        for raw_line in content.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                in_app = line[1..line.len() - 1].trim().eq_ignore_ascii_case("App");
                continue;
            }
            if in_app && let Some((k, v)) = line.split_once('=') {
                let key = k.trim().to_ascii_lowercase();
                let val = v.trim();
                if !val.is_empty() {
                    map.insert(key, val.to_owned());
                }
            }
        }

        Self {
            version: map.remove("version"),
            remoting_name: map.remove("remotingname"),
            source_repository: map.remove("sourcerepository"),
            build_id: map.remove("buildid"),
            vendor: map.remove("vendor"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_inference_keeps_source_and_channel_separate() {
        assert_eq!(
            FirefoxChannel::infer(
                Some("https://hg.mozilla.org/releases/mozilla-release"),
                Some("firefox"),
                Some("firefox"),
                Some("162.0.1"),
            ),
            FirefoxChannel::Stable
        );
        assert_eq!(
            FirefoxChannel::infer(
                Some("https://hg.mozilla.org/mozilla-central"),
                Some("firefox-nightly"),
                Some("firefox-nightly"),
                Some("164.0a1"),
            ),
            FirefoxChannel::Nightly
        );
        assert_eq!(
            FirefoxChannel::infer(None, None, Some("firefox-esr"), Some("140.2.0esr")),
            FirefoxChannel::Esr
        );
        assert_eq!(
            FirefoxChannel::infer(None, Some("firefox-beta"), Some("firefox"), Some("163.0b3")),
            FirefoxChannel::Beta
        );
        assert_eq!(
            FirefoxChannel::infer(None, None, Some("firefox-unknown"), Some("162.0.1~build1")),
            FirefoxChannel::Unknown
        );
    }

    #[test]
    fn parses_application_ini_app_section_only() {
        let ini = r#"
; comment
[App]
Vendor=Mozilla
RemotingName=firefox-nightly
Version=164.0a1
BuildID=20261218090000
SourceRepository=https://hg.mozilla.org/mozilla-central

[Gecko]
Version=999.0
"#;
        let parsed = ApplicationIni::parse(ini);
        assert_eq!(parsed.vendor.as_deref(), Some("Mozilla"));
        assert_eq!(parsed.remoting_name.as_deref(), Some("firefox-nightly"));
        assert_eq!(parsed.version.as_deref(), Some("164.0a1"));
        assert_eq!(
            parsed.source_repository.as_deref(),
            Some("https://hg.mozilla.org/mozilla-central")
        );
    }
}
