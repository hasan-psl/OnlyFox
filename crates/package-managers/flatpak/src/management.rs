//! Flatpak-specific management and policy interfaces.
//!
//! Flatpak manages updates via configured remotes, branches, masks, and
//! system vs. user scopes—NOT via APT preferences or pinning. These types stay
//! strictly isolated from `onlyfox-pkg-apt` and from `onlyfox-core`'s common trait.

use onlyfox_core::{BackendError, InstallSource, SourcePolicyCapability, SourcePolicySupport};

/// Flatpak installation scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FlatpakScope {
    /// System-wide (`/var/lib/flatpak`).
    System,
    /// Per-user (`~/.local/share/flatpak`).
    User,
}

/// Configured Flatpak remote metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatpakRemoteInfo {
    /// Remote name (e.g., `"flathub"`, `"flathub-beta"`).
    pub name: String,
    /// Scope where this remote is configured.
    pub scope: FlatpakScope,
    /// Whether the remote is currently disabled.
    pub disabled: bool,
}

/// Flatpak-specific update policy state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatpakPolicyStatus {
    /// Scope inspected.
    pub scope: FlatpakScope,
    /// Configured remotes usable for Firefox.
    pub remotes: Vec<FlatpakRemoteInfo>,
    /// Whether `org.mozilla.firefox` is currently masked from updates.
    pub masked: bool,
}

/// Independent backend contract for future Flatpak management operations.
pub trait FlatpakManagementBackend: Send + Sync {
    /// Report Flatpak's independent policy capability.
    fn policy_capability(&self) -> SourcePolicyCapability {
        SourcePolicyCapability {
            source: InstallSource::Flatpak,
            support: SourcePolicySupport::ReadOnly,
            scope_note: "Controlled by Flatpak remotes, branches, and masks, not APT preferences.",
        }
    }

    /// Inspect remotes and mask status for `scope` read-only.
    fn policy_status(&self, scope: FlatpakScope) -> Result<FlatpakPolicyStatus, BackendError>;
}
