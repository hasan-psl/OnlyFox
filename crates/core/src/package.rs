//! Source-agnostic package backend interfaces implemented by APT, Snap,
//! Flatpak, AppImage, and future distribution backends.
//!
//! **Design invariant:** Common traits deliberately avoid package-manager-specific
//! concepts (such as APT pinning priorities, deb822 files, Snap refresh holds,
//! or Flatpak remotes). Each backend exposes its own specific policy/repository
//! types inside its own crate.

use crate::error::BackendError;
use crate::installation::{DetectionDiagnostic, FirefoxChannel, InstallSource, Installation};

/// Outcome returned by a single source backend's read-only detection pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackendDetection {
    /// Installations discovered by this backend.
    pub installations: Vec<Installation>,
    /// Backend-level diagnostics (e.g., command unavailable, permission denied).
    pub diagnostics: Vec<DetectionDiagnostic>,
    /// Whether the backend tool/source itself appears available on this host.
    pub available: bool,
}

impl BackendDetection {
    /// Helper for a clean unavailable backend result.
    pub fn unavailable(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            installations: Vec::new(),
            diagnostics: vec![DetectionDiagnostic::info(code, message)],
            available: false,
        }
    }
}

/// Read-only installation detection contract implemented by package-manager crates.
pub trait PackageBackend: Send + Sync {
    /// Package source represented by this backend.
    fn source_kind(&self) -> InstallSource;

    /// Discover all Firefox installations managed by this backend without modifying the system.
    fn detect(&self) -> Result<BackendDetection, BackendError>;
}

/// Source-agnostic version availability snapshot for a single Firefox channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelVersionStatus {
    /// Source managing this channel.
    pub source: InstallSource,
    /// Release channel (separate from `source`).
    pub channel: FirefoxChannel,
    /// Currently installed version, if installed via this source.
    pub installed_version: Option<String>,
    /// Latest available candidate version reported by this source, if known.
    pub candidate_version: Option<String>,
    /// Origin/remote/store name hint, if reported.
    pub origin: Option<String>,
    /// Operational diagnostics for this query.
    pub diagnostics: Vec<DetectionDiagnostic>,
}

impl ChannelVersionStatus {
    /// Whether both installed and candidate versions are known and differ.
    pub fn update_available(&self) -> bool {
        match (&self.installed_version, &self.candidate_version) {
            (Some(inst), Some(cand)) => inst != cand,
            _ => false,
        }
    }
}

/// Generic source-policy support level (does not assume APT-style pinning).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourcePolicySupport {
    /// Backend supports configuring source/update policy natively.
    Supported,
    /// Backend exposes policy state read-only.
    ReadOnly,
    /// Backend does not expose configurable source preference policies.
    Unsupported,
}

/// Source-agnostic capability description for a backend's policy model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourcePolicyCapability {
    /// Package source owning this policy model.
    pub source: InstallSource,
    /// Support level.
    pub support: SourcePolicySupport,
    /// Concise explanation of scope (e.g., `"APT pinning affects APT packages only"`).
    pub scope_note: &'static str,
}

/// Optional read-only version-inspection contract for backends that expose
/// candidate/update metadata without mutating the system.
pub trait VersionInspector: Send + Sync {
    /// Package source represented by this inspector.
    fn source_kind(&self) -> InstallSource;

    /// Inspect installed and candidate versions for a Firefox channel.
    fn inspect_channel(
        &self,
        channel: FirefoxChannel,
    ) -> Result<ChannelVersionStatus, BackendError>;
}
