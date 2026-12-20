//! Pure UI view-model types independent of GTK widgets and backend transport.

use std::path::PathBuf;

/// Connection state of the privileged `onlyfox-daemon` system service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServiceStatus {
    /// Connected to the system service.
    Connected {
        /// Version string reported by the service.
        version: String,
    },
    /// Service is not yet implemented or unreachable.
    Unavailable {
        /// Short human-readable explanation safe to display in the UI.
        reason: String,
    },
}

impl ServiceStatus {
    /// Whether the privileged system service is currently connected.
    pub fn is_connected(&self) -> bool {
        matches!(self, Self::Connected { .. })
    }

    /// Short accessible label suitable for badges and status rows.
    pub fn badge_label(&self) -> &'static str {
        match self {
            Self::Connected { .. } => "Connected",
            Self::Unavailable { .. } => "Offline",
        }
    }
}

/// Official project and author metadata shared by the About page and dialog.
pub(crate) mod app_meta {
    pub(crate) const REPO_URL: &str = "https://github.com/hasan-psl/OnlyFox";
    pub(crate) const ISSUES_URL: &str = "https://github.com/hasan-psl/OnlyFox/issues";
    pub(crate) const AUTHOR_NAME: &str = "Hasan Imroz";
    pub(crate) const AUTHOR_GITHUB_URL: &str = "https://github.com/hasan-psl";
    pub(crate) const AUTHOR_GITHUB_HANDLE: &str = "@hasan-psl";
    pub(crate) const AUTHOR_EMAIL: &str = "hasanimroz.personal@gmail.com";
    pub(crate) const AUTHOR_AVATAR_URL: &str = "https://github.com/hasan-psl.png?size=256";
    pub(crate) const COPYRIGHT: &str = "© 2026 Hasan Imroz";
    pub(crate) const LICENSE_LABEL: &str = "GPL-3.0-or-later";
    pub(crate) const DESCRIPTION: &str = "Linux-exclusive Firefox installation, repository, policy, diagnostics, and profile administration.";
}

/// Configuration supplied by `onlyfox-desktop` when starting the UI.
#[derive(Debug, Clone)]
pub struct UiConfig {
    /// Reverse-DNS GTK application ID (e.g., `org.onlyfox.Desktop`).
    pub app_id: &'static str,
    /// Application semantic version string.
    pub version: &'static str,
    /// User configuration directory.
    pub config_dir: PathBuf,
    /// User application-data directory.
    pub data_dir: PathBuf,
    /// User cache directory (used for optional cached author avatar).
    pub cache_dir: PathBuf,
    /// User backup directory.
    pub backup_dir: PathBuf,
    /// Initial connection status of the privileged system service.
    pub service_status: ServiceStatus,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_status_helpers_match_variants() {
        let offline = ServiceStatus::Unavailable {
            reason: "not started".to_owned(),
        };
        assert!(!offline.is_connected());
        assert_eq!(offline.badge_label(), "Offline");

        let online = ServiceStatus::Connected {
            version: "0.1.0".to_owned(),
        };
        assert!(online.is_connected());
        assert_eq!(online.badge_label(), "Connected");
    }
}
