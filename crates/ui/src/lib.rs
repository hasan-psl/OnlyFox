//! GTK4 + libadwaita presentation layer and thin theme-renderer adapter.
//!
//! Communicates with backend functionality exclusively through [`BackendPort`]
//! and view-model snapshots supplied by `onlyfox-desktop`—never calls D-Bus,
//! package managers, or privileged system operations directly.

mod app;
mod branding;
mod components;
mod dialogs;
mod gsk_adapter;
mod model;
mod navigation;
mod pages;
mod remediation;
mod snapshot;
mod theme_adapter;
mod window;

pub use app::run_app;
pub use model::{ServiceStatus, UiConfig};
pub use navigation::{DESTINATIONS, Destination, DestinationSpec};
pub use snapshot::{
    AppSnapshot, AptPreferenceChoice, BackendPort, CommandResult, CommandStatus, DiagnosticRow,
    FirefoxChannelChoice, InstallationRow, PolicyCardView, ProfileRow, RepoSourceEntryRow,
    RepositoryView, RowTone, ServiceInstallInfo, SourceSummaryRow, UpdateCheckState, UserCommand,
    format_bytes, format_relative_time,
};

/// Runtime version information reported by the linked GTK4 and libadwaita libraries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolkitVersions {
    /// Linked GTK4 `(major, minor, micro)` version.
    pub gtk: (u32, u32, u32),
    /// Linked libadwaita `(major, minor, micro)` version, if GTK has been
    /// initialized on the current thread (`libadwaita-rs` asserts GTK init).
    pub libadwaita: Option<(u32, u32, u32)>,
}

/// Query runtime versions of the linked GTK4 and libadwaita C libraries without
/// requiring a display server or panicking when GTK is not yet initialized.
pub fn toolkit_versions() -> ToolkitVersions {
    let gtk = (
        gtk4::major_version(),
        gtk4::minor_version(),
        gtk4::micro_version(),
    );

    let libadwaita = gtk4::is_initialized_main_thread().then(|| {
        (
            libadwaita::major_version(),
            libadwaita::minor_version(),
            libadwaita::micro_version(),
        )
    });

    ToolkitVersions { gtk, libadwaita }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toolkit_versions_does_not_panic_without_gtk_init() {
        let versions = toolkit_versions();
        assert!(versions.gtk.0 >= 4);
    }
}
