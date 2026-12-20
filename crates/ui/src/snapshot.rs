//! Transport-agnostic UI snapshot view-models and backend command port.
//!
//! Keeps `onlyfox-ui` cleanly decoupled from D-Bus, package-manager crates,
//! profile filesystem I/O, and detection internals.

use crate::model::ServiceStatus;

/// Outcome classification matching `onlyfox-ipc` without linking `zbus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandStatus {
    /// Operation completed successfully.
    Succeeded,
    /// Privileged system daemon could not be reached.
    ServiceUnavailable,
    /// Polkit denied authorization or authentication was cancelled.
    AuthorizationDenied,
    /// Operation failed during validation or execution.
    Failed,
    /// Operation timed out or was interrupted.
    Interrupted,
    /// Operation is unsupported on this host.
    Unsupported,
}

impl CommandStatus {
    /// Whether the operation succeeded.
    pub fn is_succeeded(self) -> bool {
        self == Self::Succeeded
    }
}

/// Firefox release channel selection for APT actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirefoxChannelChoice {
    /// Stable release (`firefox`).
    Stable,
    /// Extended Support Release (`firefox-esr`).
    Esr,
    /// Beta channel (`firefox-beta`).
    Beta,
    /// Nightly channel (`firefox-nightly`).
    Nightly,
}

impl FirefoxChannelChoice {
    /// Display label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Stable => "Stable",
            Self::Esr => "ESR",
            Self::Beta => "Beta",
            Self::Nightly => "Nightly",
        }
    }
}

/// APT package-source preference selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AptPreferenceChoice {
    /// Pin official Mozilla APT packages above Ubuntu transitional wrappers.
    PreferMozillaApt,
    /// Follow distribution defaults (remove OnlyFox pin override).
    PreferDistroDefault,
    /// Remove OnlyFox pinning rules without forcing either source.
    NoPreference,
}

impl AptPreferenceChoice {
    /// Ordered list of choices.
    pub const ALL: [Self; 3] = [
        Self::PreferMozillaApt,
        Self::PreferDistroDefault,
        Self::NoPreference,
    ];

    /// Display label.
    pub fn label(self) -> &'static str {
        match self {
            Self::PreferMozillaApt => "Prefer Mozilla APT",
            Self::PreferDistroDefault => "Follow Distribution Default",
            Self::NoPreference => "No OnlyFox Pin Override",
        }
    }

    /// Parse index from [`Self::ALL`].
    pub fn from_index(index: u32) -> Self {
        match index {
            1 => Self::PreferDistroDefault,
            2 => Self::NoPreference,
            _ => Self::PreferMozillaApt,
        }
    }
}

/// Command dispatched from the UI to the background worker thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UserCommand {
    /// Refresh installations, profiles, repositories, policies, diagnostics, and daemon status.
    RefreshAll,
    /// Probe remote HTTPS availability of the official Mozilla APT repository.
    CheckRepoAvailability,
    /// Request `onlyfox-daemon` to add the approved Mozilla APT repository.
    AddMozillaRepository {
        /// Target Debian architecture (e.g., `"amd64"`).
        arch: String,
    },
    /// Request `onlyfox-daemon` to remove OnlyFox's managed Mozilla APT repository file.
    RemoveMozillaRepository,
    /// Request `onlyfox-daemon` to apply an APT-only source preference policy.
    ApplyAptPreference {
        /// Selected preference.
        preference: AptPreferenceChoice,
    },
    /// Install a Firefox channel package via `onlyfox-daemon` (APT only).
    InstallFirefoxApt {
        /// Target channel.
        channel: FirefoxChannelChoice,
    },
    /// Update a Firefox channel package via `onlyfox-daemon` (APT only).
    UpdateFirefoxApt {
        /// Target channel.
        channel: FirefoxChannelChoice,
    },
    /// Remove a Firefox channel package via `onlyfox-daemon` (APT only).
    RemoveFirefoxApt {
        /// Target channel.
        channel: FirefoxChannelChoice,
    },
    /// Run a source-sensitive read-only update check for a single installation.
    CheckInstallationUpdate {
        /// Target installation identifier.
        installation_id: String,
    },
    /// Force-close actively running processes belonging to a single installation.
    ForceStopInstallation {
        /// Target installation identifier.
        installation_id: String,
    },
}

impl UserCommand {
    /// Short progress label displayed while the command executes off-thread.
    pub fn progress_label(&self) -> &'static str {
        match self {
            Self::RefreshAll => "Scanning installations, profiles, and repositories…",
            Self::CheckRepoAvailability => "Checking Mozilla APT repository availability…",
            Self::AddMozillaRepository { .. } => "Configuring Mozilla APT repository…",
            Self::RemoveMozillaRepository => "Removing OnlyFox Mozilla APT repository…",
            Self::ApplyAptPreference { .. } => "Applying APT source preference…",
            Self::InstallFirefoxApt { .. } => "Installing Firefox via APT…",
            Self::UpdateFirefoxApt { .. } => "Updating Firefox via APT…",
            Self::RemoveFirefoxApt { .. } => "Removing Firefox APT package…",
            Self::CheckInstallationUpdate { .. } => "Checking for updates…",
            Self::ForceStopInstallation { .. } => "Stopping running Firefox instance…",
        }
    }
}

/// Result returned from executing a [`UserCommand`].
#[derive(Debug, Clone)]
pub struct CommandResult {
    /// Status classification.
    pub status: CommandStatus,
    /// Honest human-readable outcome message.
    pub message: String,
    /// Refreshed application snapshot (present on refresh or after successful mutations).
    pub snapshot: Option<AppSnapshot>,
}

/// Transport-agnostic execution port implemented by `apps/desktop`.
pub trait BackendPort: Send + Sync {
    /// Execute a command on a background thread (never called on the GTK main thread).
    fn execute(&self, command: UserCommand) -> CommandResult;
}

/// Semantic severity tone shared across UI rows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RowTone {
    /// Neutral informational state.
    #[default]
    Neutral,
    /// Accent/highlighted informational state.
    Accent,
    /// Warning or degraded state.
    Warning,
    /// Error or broken state.
    Error,
    /// Healthy or verified state.
    Success,
}

/// Per-source detection availability summary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceSummaryRow {
    /// Source label (e.g., `"APT"`, `"Snap"`, `"Flatpak"`, `"AppImage"`).
    pub source_label: String,
    /// Whether this source tool/root was available.
    pub available: bool,
    /// Number of Firefox installations found from this source.
    pub count: usize,
}

/// Source-sensitive update-check result for a single detected installation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum UpdateCheckState {
    /// No update check has been executed for this installation yet.
    #[default]
    NotChecked,
    /// Installed version matches or exceeds the latest known version.
    UpToDate {
        /// Currently installed version string.
        installed_version: String,
        /// Latest known version string.
        latest_version: String,
        /// Unix timestamp (seconds) when the check ran.
        checked_at_epoch: u64,
        /// Optional context note (e.g., `"Checked local APT package cache."`).
        note: Option<String>,
    },
    /// A newer version is available from the installation's owning source.
    UpdateAvailable {
        /// Currently installed version string.
        installed_version: String,
        /// Latest available version string.
        latest_version: String,
        /// Unix timestamp (seconds) when the check ran.
        checked_at_epoch: u64,
        /// Optional context note.
        note: Option<String>,
    },
    /// Update checking failed or is unsupported for this source.
    Unavailable {
        /// Honest human-readable reason.
        reason: String,
        /// Unix timestamp (seconds) when the check ran.
        checked_at_epoch: u64,
    },
}

impl UpdateCheckState {
    /// Whether an update is confirmed available right now.
    pub fn is_update_available(&self) -> bool {
        matches!(self, Self::UpdateAvailable { .. })
    }
}

/// UI projection of a detected Firefox installation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallationRow {
    /// Unique identifier.
    pub id: String,
    /// Display heading (e.g., `"Firefox Stable"`).
    pub title: String,
    /// Version string, if known.
    pub version: String,
    /// Release channel label (separate from source).
    pub channel_label: String,
    /// Package source label (separate from channel).
    pub source_label: String,
    /// Package identifier, if known.
    pub package_id: Option<String>,
    /// Target architecture, if known.
    pub architecture: Option<String>,
    /// Ownership summary.
    pub ownership_label: String,
    /// Update mechanism summary.
    pub update_mechanism_label: String,
    /// Health badge text.
    pub health_label: String,
    /// Health badge tone.
    pub health_tone: RowTone,
    /// Detection confidence text.
    pub confidence_label: String,
    /// Executable path, if known.
    pub executable_path: Option<String>,
    /// Installation directory or bundle path, if known.
    pub install_location: Option<String>,
    /// Whether `/usr/bin/firefox` resolves to this installation.
    pub is_default_command: bool,
    /// Optional APT channel enabling daemon-gated Update/Remove controls.
    pub apt_channel: Option<FirefoxChannelChoice>,
    /// Latest source-sensitive update-check state for this installation.
    pub update_status: UpdateCheckState,
    /// PIDs owned by the current user actively running from this installation.
    pub running_pids: Vec<u32>,
    /// Concise per-installation diagnostics.
    pub diagnostics: Vec<String>,
}

/// UI projection of a discovered Firefox profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileRow {
    /// Unique identifier.
    pub id: String,
    /// Profile display name.
    pub name: String,
    /// Root location kind (e.g., `"Native (~/.mozilla)"`).
    pub root_label: String,
    /// Directory path.
    pub path: String,
    /// Whether listed in `profiles.ini`.
    pub registered_in_ini: bool,
    /// Whether default for an installation or legacy default.
    pub is_default: bool,
    /// Formatted storage size (e.g., `"412.3 MiB"`).
    pub storage_label: String,
    /// Whether storage calculation skipped external symlinks or hit unreadable entries.
    pub storage_partial: bool,
    /// Lock status label (e.g., `"In use (PID 37007)"`, `"Not locked"`, `"Stale lock"`).
    pub lock_label: String,
    /// Lock status badge tone.
    pub lock_tone: RowTone,
    /// Last Firefox version from `compatibility.ini`, if known.
    pub last_version: Option<String>,
    /// Summary of non-exclusive installation associations.
    pub associations_label: Option<String>,
    /// Per-profile diagnostics.
    pub diagnostics: Vec<String>,
}

/// UI projection of a discovered Mozilla APT source file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoSourceEntryRow {
    /// File path on disk.
    pub path: String,
    /// Format label (`deb822` / `legacy .list`).
    pub format_label: String,
    /// Whether managed by OnlyFox.
    pub managed_by_onlyfox: bool,
    /// Whether enabled.
    pub enabled: bool,
    /// Declared `Signed-By` path.
    pub signed_by: Option<String>,
}

/// UI projection of repository verification status.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RepositoryView {
    /// Whether an enabled Mozilla APT source exists.
    pub repo_configured: bool,
    /// Primary active source path, if any.
    pub source_file: Option<String>,
    /// All discovered source files.
    pub discovered_sources: Vec<RepoSourceEntryRow>,
    /// Whether the signing key passed trusted OpenPGP fingerprint verification.
    pub signing_key_valid: bool,
    /// Signing key path, if present.
    pub signing_key_path: Option<String>,
    /// Verified primary fingerprints (or empty if missing/unverified).
    pub key_fingerprints: Vec<String>,
    /// Detected repository/key/pinning conflicts.
    pub conflicts: Vec<String>,
    /// Availability status label.
    pub availability_label: String,
    /// Availability badge tone.
    pub availability_tone: RowTone,
    /// Extra verification notes.
    pub notes: Vec<String>,
    /// Whether an OnlyFox-managed repo file is present and removable.
    pub has_onlyfox_managed_repo: bool,
    /// Whether an external (non-OnlyFox) Mozilla repo file exists (blocks overwrite).
    pub has_external_mozilla_repo: bool,
    /// Default host Debian architecture hint (e.g., `"amd64"`).
    pub host_arch: String,
}

/// UI projection of a single package manager's independent source-policy model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyCardView {
    /// Source label (`"APT"`, `"Snap"`, `"Flatpak"`, `"AppImage"`).
    pub source_label: String,
    /// Support status badge (`"Supported"`, `"Read-only"`, `"Unsupported"`).
    pub support_label: String,
    /// Badge tone.
    pub support_tone: RowTone,
    /// Scope note clarifying what this policy controls.
    pub scope_note: String,
    /// Discovered rules or state lines.
    pub rules: Vec<String>,
    /// Policy conflicts (if any).
    pub conflicts: Vec<String>,
    /// Whether OnlyFox exposes interactive APT preference controls here.
    pub is_apt_editable: bool,
}

/// UI projection of a diagnostic finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticRow {
    /// Stable code.
    pub code: String,
    /// Severity label (`"Error"`, `"Warning"`, `"Info"`).
    pub severity_label: String,
    /// Badge tone.
    pub severity_tone: RowTone,
    /// Category label.
    pub category_label: String,
    /// Finding title.
    pub title: String,
    /// Detailed explanation.
    pub summary: String,
    /// Suggested remediation step.
    pub remediation: Option<String>,
}

/// Read-only filesystem check of whether `onlyfox-daemon` system assets are installed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServiceInstallInfo {
    /// `/usr/libexec/onlyfox-daemon` exists.
    pub binary_present: bool,
    /// `/usr/lib/systemd/system/onlyfox-daemon.service` exists.
    pub systemd_unit_present: bool,
    /// `/usr/share/dbus-1/system.d/org.onlyfox.SystemService1.conf` exists.
    pub dbus_conf_present: bool,
    /// `/usr/share/dbus-1/system-services/org.onlyfox.SystemService1.service` exists.
    pub dbus_service_present: bool,
    /// `/usr/share/polkit-1/actions/org.onlyfox.policy` exists.
    pub polkit_policy_present: bool,
}

impl ServiceInstallInfo {
    /// Whether all five required FHS daemon artifacts are present.
    pub fn is_fully_installed(&self) -> bool {
        self.binary_present
            && self.systemd_unit_present
            && self.dbus_conf_present
            && self.dbus_service_present
            && self.polkit_policy_present
    }

    /// Whether at least one daemon artifact is present (partial or full install).
    pub fn is_any_installed(&self) -> bool {
        self.binary_present
            || self.systemd_unit_present
            || self.dbus_conf_present
            || self.dbus_service_present
            || self.polkit_policy_present
    }
}

/// Complete immutable snapshot rendered across all OnlyFox desktop pages.
#[derive(Debug, Clone)]
pub struct AppSnapshot {
    /// Privileged system service status.
    pub service_status: ServiceStatus,
    /// Read-only check of whether the system service files are installed.
    pub service_install: ServiceInstallInfo,
    /// Human-readable timestamp or status of the latest scan.
    pub last_scan_label: String,
    /// Per-source detection availability summary.
    pub sources: Vec<SourceSummaryRow>,
    /// Detected Firefox installations.
    pub installations: Vec<InstallationRow>,
    /// Discovered Firefox profiles.
    pub profiles: Vec<ProfileRow>,
    /// Mozilla APT repository verification view.
    pub repository: RepositoryView,
    /// Per-source independent policy views.
    pub policies: Vec<PolicyCardView>,
    /// Evaluated diagnostics findings.
    pub diagnostics: Vec<DiagnosticRow>,
    /// Error count across diagnostic findings.
    pub error_count: usize,
    /// Warning count across diagnostic findings.
    pub warning_count: usize,
    /// Partial subsystem errors encountered during scanning.
    pub subsystem_errors: Vec<String>,
}

impl AppSnapshot {
    /// Construct an honest initial snapshot before the first background scan finishes.
    pub fn initial(service_status: ServiceStatus) -> Self {
        Self {
            service_status,
            service_install: ServiceInstallInfo::default(),
            last_scan_label: "Not scanned yet".to_owned(),
            sources: Vec::new(),
            installations: Vec::new(),
            profiles: Vec::new(),
            repository: RepositoryView {
                availability_label: "Unknown".to_owned(),
                availability_tone: RowTone::Neutral,
                host_arch: "amd64".to_owned(),
                ..Default::default()
            },
            policies: Vec::new(),
            diagnostics: Vec::new(),
            error_count: 0,
            warning_count: 0,
            subsystem_errors: Vec::new(),
        }
    }
}

/// Format a byte count into human-readable binary units (`B`, `KiB`, `MiB`, `GiB`).
pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;

    let b = bytes as f64;
    if b >= GIB {
        format!("{:.1} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.1} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

/// Format an elapsed duration since `checked_at_epoch` as a friendly relative string.
pub fn format_relative_time(checked_at_epoch: u64, now_epoch: u64) -> String {
    let elapsed = now_epoch.saturating_sub(checked_at_epoch);
    if elapsed < 60 {
        "Just now".to_owned()
    } else if elapsed < 3600 {
        let mins = elapsed / 60;
        if mins == 1 {
            "1 minute ago".to_owned()
        } else {
            format!("{mins} minutes ago")
        }
    } else if elapsed < 86_400 {
        let hours = elapsed / 3600;
        if hours == 1 {
            "1 hour ago".to_owned()
        } else {
            format!("{hours} hours ago")
        }
    } else {
        let days = elapsed / 86_400;
        if days == 1 {
            "1 day ago".to_owned()
        } else {
            format!("{days} days ago")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_relative_timestamps() {
        assert_eq!(format_relative_time(1000, 1000), "Just now");
        assert_eq!(format_relative_time(1000, 1059), "Just now");
        assert_eq!(format_relative_time(1000, 1060), "1 minute ago");
        assert_eq!(format_relative_time(1000, 1300), "5 minutes ago");
        assert_eq!(format_relative_time(1000, 4600), "1 hour ago");
        assert_eq!(format_relative_time(1000, 8200), "2 hours ago");
        assert_eq!(format_relative_time(1000, 87_400), "1 day ago");
        assert_eq!(format_relative_time(1000, 173_800), "2 days ago");
    }

    #[test]
    fn formats_storage_sizes() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2.0 KiB");
        assert_eq!(format_bytes(5 * 1024 * 1024), "5.0 MiB");
        assert_eq!(format_bytes(2 * 1024 * 1024 * 1024), "2.0 GiB");
    }

    #[test]
    fn apt_preference_index_round_trips() {
        assert_eq!(
            AptPreferenceChoice::from_index(0),
            AptPreferenceChoice::PreferMozillaApt
        );
        assert_eq!(
            AptPreferenceChoice::from_index(1),
            AptPreferenceChoice::PreferDistroDefault
        );
        assert_eq!(
            AptPreferenceChoice::from_index(2),
            AptPreferenceChoice::NoPreference
        );
    }
}
