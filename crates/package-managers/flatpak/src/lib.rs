//! Read-only Flatpak Firefox installation detector.
//!
//! Uses `flatpak list --app --columns=application:f,version:f,branch:f,arch:f,origin:f,installation:f`
//! which produces untruncated, tab-separated, locale-independent output.
//! Zero system mutations.

pub mod management;

pub use management::{
    FlatpakManagementBackend, FlatpakPolicyStatus, FlatpakRemoteInfo, FlatpakScope,
};

use std::path::PathBuf;
use std::sync::Arc;

use onlyfox_core::{
    BackendDetection, BackendError, CommandSpec, DetectionConfidence, DetectionDiagnostic,
    ExecError, FirefoxChannel, InstallSource, Installation, InstallationHealth, InstallationId,
    PackageBackend, PackageOwnership, ProcessRunner, UpdateMechanism,
};

const BACKEND_NAME: &str = "flatpak";

/// Columns specifier using `:f` (full, untruncated values).
pub const FLATPAK_COLUMNS: &str = "application:f,version:f,branch:f,arch:f,origin:f,installation:f";

/// Parsed row from `flatpak list --app --columns=...`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatpakAppRow {
    /// Reverse-DNS application ID (e.g., `org.mozilla.firefox`).
    pub application: String,
    /// Installed version string.
    pub version: String,
    /// Flatpak branch (e.g., `stable`, `beta`).
    pub branch: String,
    /// Architecture (e.g., `x86_64`, `aarch64`).
    pub arch: String,
    /// Configured remote origin (e.g., `flathub`, `flathub-beta`).
    pub origin: String,
    /// Installation scope (`system` or `user`).
    pub installation: String,
}

impl FlatpakAppRow {
    /// Whether this Flatpak entry is a Firefox installation.
    pub fn is_firefox(&self) -> bool {
        let id = self.application.to_ascii_lowercase();
        id == "org.mozilla.firefox" || id.starts_with("org.mozilla.firefox.")
    }
}

/// Parse untruncated tab-separated `flatpak list` output.
pub fn parse_flatpak_list_output(stdout: &str) -> Vec<FlatpakAppRow> {
    let mut rows = Vec::new();
    for line in stdout.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 6 {
            continue;
        }
        rows.push(FlatpakAppRow {
            application: parts[0].trim().to_owned(),
            version: parts[1].trim().to_owned(),
            branch: parts[2].trim().to_owned(),
            arch: parts[3].trim().to_owned(),
            origin: parts[4].trim().to_owned(),
            installation: parts[5].trim().to_owned(),
        });
    }
    rows
}

/// Read-only Flatpak backend querying system and user installations.
pub struct FlatpakBackend {
    runner: Arc<dyn ProcessRunner>,
    /// Optional home directory used to compute user-scope Flatpak paths.
    home_dir: Option<PathBuf>,
}

impl FlatpakBackend {
    /// Create a [`FlatpakBackend`] using the provided [`ProcessRunner`].
    pub fn new(runner: Arc<dyn ProcessRunner>) -> Self {
        Self {
            runner,
            home_dir: std::env::var_os("HOME").map(PathBuf::from),
        }
    }

    /// Create a [`FlatpakBackend`] with an explicit home directory (for tests).
    pub fn with_home(runner: Arc<dyn ProcessRunner>, home_dir: Option<PathBuf>) -> Self {
        Self { runner, home_dir }
    }

    fn map_row(&self, row: &FlatpakAppRow) -> Installation {
        let mut diagnostics = Vec::new();
        let scope = if row.installation.is_empty() {
            "unknown".to_owned()
        } else {
            row.installation.clone()
        };

        let install_base = if scope == "user" {
            self.home_dir
                .as_ref()
                .map(|h| h.join(".local/share/flatpak/app").join(&row.application))
        } else {
            Some(PathBuf::from("/var/lib/flatpak/app").join(&row.application))
        };

        let exported_bin = if scope == "user" {
            self.home_dir.as_ref().map(|h| {
                h.join(".local/share/flatpak/exports/bin")
                    .join(&row.application)
            })
        } else {
            Some(PathBuf::from("/var/lib/flatpak/exports/bin").join(&row.application))
        };

        let channel_hint = format!("{} {}", row.branch, row.origin);
        let channel = if channel_hint.to_ascii_lowercase().contains("nightly") {
            FirefoxChannel::Nightly
        } else if channel_hint.to_ascii_lowercase().contains("beta") {
            FirefoxChannel::Beta
        } else if channel_hint.to_ascii_lowercase().contains("esr") {
            FirefoxChannel::Esr
        } else {
            FirefoxChannel::infer(None, None, Some(&row.application), Some(&row.version))
        };

        if row.version.is_empty() {
            diagnostics.push(DetectionDiagnostic::info(
                "flatpak.version_missing",
                format!(
                    "Flatpak app '{}' ({scope}) did not report a version string.",
                    row.application
                ),
            ));
        }

        let confidence = if !row.version.is_empty() && !row.origin.is_empty() {
            DetectionConfidence::High
        } else {
            DetectionConfidence::Medium
        };

        Installation {
            id: InstallationId(format!(
                "flatpak:{scope}:{}:{}",
                row.application, row.branch
            )),
            version: (!row.version.is_empty()).then(|| row.version.clone()),
            channel,
            source: InstallSource::Flatpak,
            package_id: Some(row.application.clone()),
            executable_path: exported_bin,
            install_location: install_base,
            ownership: PackageOwnership::PackageManager {
                manager: "flatpak".to_owned(),
                origin: (!row.origin.is_empty()).then(|| row.origin.clone()),
                scope: Some(scope),
                transitional_to: None,
            },
            architecture: (!row.arch.is_empty()).then(|| row.arch.clone()),
            update_mechanism: UpdateMechanism::Flatpak,
            health: InstallationHealth::Healthy,
            confidence,
            is_default_command: false,
            diagnostics,
        }
    }
}

impl PackageBackend for FlatpakBackend {
    fn source_kind(&self) -> InstallSource {
        InstallSource::Flatpak
    }

    fn detect(&self) -> Result<BackendDetection, BackendError> {
        let spec = CommandSpec::new(
            "flatpak",
            ["list", "--app", &format!("--columns={FLATPAK_COLUMNS}")],
        );

        let output = match self.runner.run(&spec) {
            Ok(out) => out,
            Err(ExecError::NotFound { .. }) => {
                return Ok(BackendDetection::unavailable(
                    "flatpak.unavailable",
                    "flatpak command is not installed on this system.",
                ));
            }
            Err(source) => {
                return Err(BackendError::Exec {
                    backend: BACKEND_NAME,
                    source,
                });
            }
        };

        if !output.success() {
            return Err(BackendError::Parse {
                backend: BACKEND_NAME,
                context: "flatpak list",
                message: format!(
                    "exited with {:?}: {}",
                    output.status,
                    output.stderr_lossy().trim()
                ),
            });
        }

        let installations = parse_flatpak_list_output(&output.stdout_lossy())
            .into_iter()
            .filter(FlatpakAppRow::is_firefox)
            .map(|row| self.map_row(&row))
            .collect();

        Ok(BackendDetection {
            installations,
            diagnostics: Vec::new(),
            available: true,
        })
    }
}
