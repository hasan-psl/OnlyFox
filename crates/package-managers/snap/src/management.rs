//! Snap-specific management and policy interfaces.
//!
//! Snap manages Firefox updates via `snapd` channel tracking and refresh holds,
//! NOT via APT preferences or pinning. These types stay strictly isolated from
//! `onlyfox-pkg-apt` and from `onlyfox-core`'s common interface.

use onlyfox_core::{BackendError, FirefoxChannel, SourcePolicyCapability, SourcePolicySupport};

/// Snap channel tracking risk level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SnapRiskLevel {
    /// `stable` risk level.
    Stable,
    /// `candidate` risk level.
    Candidate,
    /// `beta` risk level.
    Beta,
    /// `edge` risk level.
    Edge,
}

/// Snap-specific refresh and channel-tracking policy status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapPolicyStatus {
    /// Currently tracked channel name (e.g., `"latest/stable"`, `"esr/stable"`).
    pub tracking_channel: Option<String>,
    /// Whether automatic `snapd` refreshes are currently held.
    pub refresh_held: bool,
    /// Optional human-readable hold expiration timestamp.
    pub hold_until: Option<String>,
}

/// Independent backend contract for future Snap management operations.
///
/// Mutating Snap operations are intentionally not enabled in this milestone;
/// APT preferences never control Snap packages.
pub trait SnapManagementBackend: Send + Sync {
    /// Report Snap's independent policy capability (`snapd` channel tracking/holds).
    fn policy_capability(&self) -> SourcePolicyCapability {
        SourcePolicyCapability {
            source: onlyfox_core::InstallSource::Snap,
            support: SourcePolicySupport::ReadOnly,
            scope_note: "Controlled by snapd channel tracking and refresh holds, not APT preferences.",
        }
    }

    /// Inspect the current Snap refresh/channel policy status read-only.
    fn policy_status(&self) -> Result<SnapPolicyStatus, BackendError>;

    /// Map a requested [`FirefoxChannel`] to the Snap track/risk string, if supported.
    fn channel_spec(&self, channel: FirefoxChannel) -> Option<&'static str> {
        match channel {
            FirefoxChannel::Stable => Some("latest/stable"),
            FirefoxChannel::Esr => Some("esr/stable"),
            FirefoxChannel::Beta => Some("latest/beta"),
            FirefoxChannel::Nightly => Some("latest/edge"),
            FirefoxChannel::Unknown => None,
        }
    }
}
