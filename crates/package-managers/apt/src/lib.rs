//! Read-only Debian/Ubuntu APT Firefox installation detector.
//!
//! Uses `dpkg-query` with an explicit tab-separated `--showformat` (never
//! localized text), inspects `application.ini` for authoritative channel
//! corroboration, and detects Ubuntu's transitional `firefox` APT wrapper that
//! delegates to Snap. Zero system mutations.

pub mod keyring;
pub mod policy;
pub mod repository;

pub use keyring::{
    DiscoveredKeyFile, GpgKeyRecord, KeyVerificationResult, MAX_SIGNING_KEY_BYTES,
    MOZILLA_TRUSTED_FINGERPRINTS, discover_signing_keys, parse_gpg_colons,
    validate_armored_pgp_key, verify_key_bytes_with_runner, verify_key_file_with_runner,
};
pub use policy::{
    AptPackageInspector, AptPackagePolicy, AptPinRule, AptPolicyStatus, AptVersionEntry,
    inspect_apt_preferences, parse_apt_cache_policy, parse_apt_preferences,
};
pub use repository::{
    AptOpReport, AptPackageAction, AptSourcePreference, BACKUP_DIR_REL,
    EXISTING_MOZILLA_SOURCES_REL, MANAGED_PREFERENCES_REL, MANAGED_SOURCES_REL,
    MOZILLA_APT_COMPONENT, MOZILLA_APT_SUITE, MOZILLA_APT_URI, MOZILLA_KEYRING_REL,
    RepoSourceFormat, RepositoryAvailability, RepositoryConfigEntry, RepositoryConflict,
    RepositoryVerification, allowlisted_package_for_channel, check_repository_availability,
    discover_mozilla_sources, render_apt_preferences, render_mozilla_sources,
    validate_architecture,
};

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use onlyfox_core::{
    ApplicationIni, BackendDetection, BackendError, CommandSpec, DetectionConfidence,
    DetectionDiagnostic, ExecError, FirefoxChannel, InstallSource, Installation,
    InstallationHealth, InstallationId, PackageBackend, PackageOwnership, ProcessRunner,
    UpdateMechanism,
};

const BACKEND_NAME: &str = "apt";

/// Known Firefox package patterns queried via `dpkg-query`.
const DPKG_PATTERNS: &[&str] = &[
    "firefox",
    "firefox-esr",
    "firefox-beta",
    "firefox-nightly",
    "firefox-devedition",
];

/// Machine-readable `dpkg-query` format string.
pub const DPKG_SHOWFORMAT: &str =
    "${Package}\t${db:Status-Abbrev}\t${Version}\t${Architecture}\t${Maintainer}\t${Depends}\n";

/// Parsed row from `dpkg-query --show --showformat`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DpkgPackageRow {
    /// Debian package name.
    pub package: String,
    /// `db:Status-Abbrev` (e.g., `"ii "`, `"rc "`).
    pub status_abbrev: String,
    /// Package version string.
    pub version: String,
    /// Package architecture (e.g., `"amd64"`).
    pub architecture: String,
    /// Package maintainer string (used only as an origin hint, never locale-sensitive).
    pub maintainer: String,
    /// `Depends` field (used to detect Ubuntu transitional `snapd` wrappers).
    pub depends: String,
}

impl DpkgPackageRow {
    /// Whether this package is currently fully installed (`ii`).
    pub fn is_installed(&self) -> bool {
        self.status_abbrev.trim_start().starts_with("ii")
    }

    /// Whether the package is in a half-installed/broken/unpacked state.
    pub fn is_broken_state(&self) -> bool {
        let s = self.status_abbrev.trim();
        !s.is_empty() && !s.starts_with("ii") && !s.starts_with("rc") && !s.starts_with("un")
    }

    /// Whether this package looks like Ubuntu's transitional Snap wrapper.
    pub fn is_transitional_snap_wrapper(&self) -> bool {
        self.version.contains("snap")
            || self
                .depends
                .split(',')
                .any(|d| d.trim().starts_with("snapd"))
    }
}

/// Parse structured tab-separated `dpkg-query` output.
pub fn parse_dpkg_query_output(stdout: &str) -> Vec<DpkgPackageRow> {
    let mut rows = Vec::new();
    for line in stdout.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let mut fields = line.split('\t');
        let Some(package) = fields.next() else {
            continue;
        };
        let Some(status_abbrev) = fields.next() else {
            continue;
        };
        let version = fields.next().unwrap_or("").trim().to_owned();
        let architecture = fields.next().unwrap_or("").trim().to_owned();
        let maintainer = fields.next().unwrap_or("").trim().to_owned();
        let depends = fields.next().unwrap_or("").trim().to_owned();

        rows.push(DpkgPackageRow {
            package: package.trim().to_owned(),
            status_abbrev: status_abbrev.to_owned(),
            version,
            architecture,
            maintainer,
            depends,
        });
    }
    rows
}

/// Parse a repository origin hint from `dpkg-query` maintainer metadata and
/// `apt-cache policy <pkg>` output (`500 https://packages.mozilla.org/...`).
pub fn detect_origin_from_policy(policy_stdout: &str, maintainer: &str) -> Option<String> {
    let mut saw_installed_marker = false;
    for line in policy_stdout.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("***") {
            saw_installed_marker = true;
            continue;
        }
        if saw_installed_marker {
            if trimmed.contains("packages.mozilla.org") {
                return Some("packages.mozilla.org".to_owned());
            }
            if trimmed.contains("ubuntu.com") || trimmed.contains("archive.ubuntu.com") {
                return Some("ubuntu-archive".to_owned());
            }
            if trimmed.contains("ppa.launchpadcontent.net") || trimmed.contains("launchpad.net") {
                return Some("launchpad-ppa".to_owned());
            }
            saw_installed_marker = false;
        }
    }

    let m = maintainer.to_ascii_lowercase();
    if m.contains("mozilla") && !m.contains("ubuntu") {
        Some("mozilla".to_owned())
    } else if m.contains("ubuntu") {
        Some("ubuntu-archive".to_owned())
    } else {
        None
    }
}

/// Read-only APT backend using structured `dpkg-query` + filesystem inspection.
pub struct AptBackend {
    runner: Arc<dyn ProcessRunner>,
    /// Filesystem root prefix (`"/"` in production; temp dir in tests).
    fs_root: PathBuf,
}

impl AptBackend {
    /// Create an [`AptBackend`] targeting the real host filesystem (`/`).
    pub fn new(runner: Arc<dyn ProcessRunner>) -> Self {
        Self {
            runner,
            fs_root: PathBuf::from("/"),
        }
    }

    /// Create an [`AptBackend`] rooted at `fs_root` (for deterministic tests).
    pub fn with_root(runner: Arc<dyn ProcessRunner>, fs_root: impl Into<PathBuf>) -> Self {
        Self {
            runner,
            fs_root: fs_root.into(),
        }
    }

    fn map_row(&self, row: &DpkgPackageRow) -> Installation {
        let mut diagnostics = Vec::new();
        let is_transitional = row.is_transitional_snap_wrapper();

        let install_dir = self.fs_root.join("usr/lib").join(&row.package);
        let executable_candidate = install_dir.join("firefox");
        let binary_fallback = self.fs_root.join("usr/bin").join(&row.package);
        let ini_path = install_dir.join("application.ini");

        let ini = fs::read_to_string(&ini_path)
            .ok()
            .map(|content| ApplicationIni::parse(&content));

        let (executable_path, install_location) = if is_transitional {
            diagnostics.push(DetectionDiagnostic::warning(
                "apt.transitional_snap_wrapper",
                format!(
                    "APT package '{}' is a transitional wrapper delegating to Snap.",
                    row.package
                ),
            ));
            (binary_fallback.exists().then_some(binary_fallback), None)
        } else if executable_candidate.exists() {
            (Some(executable_candidate), Some(install_dir.clone()))
        } else if binary_fallback.exists() {
            diagnostics.push(DetectionDiagnostic::warning(
                "apt.missing_lib_executable",
                format!(
                    "Expected executable '{}' not found; using '{}'.",
                    executable_candidate.display(),
                    binary_fallback.display()
                ),
            ));
            (
                Some(binary_fallback),
                install_dir.exists().then_some(install_dir.clone()),
            )
        } else {
            diagnostics.push(DetectionDiagnostic::warning(
                "apt.executable_missing",
                format!("No executable located for APT package '{}'.", row.package),
            ));
            (None, install_dir.exists().then_some(install_dir.clone()))
        };

        let origin = self.query_origin(&row.package, &row.maintainer);

        let version = ini
            .as_ref()
            .and_then(|i| i.version.clone())
            .or_else(|| (!row.version.is_empty()).then(|| row.version.clone()));

        let channel = FirefoxChannel::infer(
            ini.as_ref().and_then(|i| i.source_repository.as_deref()),
            ini.as_ref().and_then(|i| i.remoting_name.as_deref()),
            Some(&row.package),
            version.as_deref(),
        );

        let health = if row.is_broken_state() {
            diagnostics.push(DetectionDiagnostic::error(
                "apt.broken_package_state",
                format!(
                    "Package '{}' has non-installed dpkg status '{}'.",
                    row.package,
                    row.status_abbrev.trim()
                ),
            ));
            InstallationHealth::Broken
        } else if is_transitional {
            InstallationHealth::Warning
        } else if executable_path.is_some() {
            InstallationHealth::Healthy
        } else {
            InstallationHealth::Broken
        };

        let confidence = if ini.is_some() && executable_path.is_some() {
            DetectionConfidence::High
        } else if !row.version.is_empty() {
            if ini.is_none() && !is_transitional {
                diagnostics.push(DetectionDiagnostic::info(
                    "apt.application_ini_unavailable",
                    format!(
                        "Could not read '{}' for channel/version corroboration.",
                        ini_path.display()
                    ),
                ));
            }
            DetectionConfidence::Medium
        } else {
            DetectionConfidence::Low
        };

        let display_exec = executable_path.map(|p| self.strip_test_root(p));
        let display_loc = install_location.map(|p| self.strip_test_root(p));

        Installation {
            id: InstallationId(format!("apt:{}", row.package)),
            version,
            channel,
            source: InstallSource::Apt,
            package_id: Some(row.package.clone()),
            executable_path: display_exec,
            install_location: display_loc,
            ownership: PackageOwnership::PackageManager {
                manager: "dpkg/apt".to_owned(),
                origin,
                scope: Some("system".to_owned()),
                transitional_to: is_transitional.then_some(InstallSource::Snap),
            },
            architecture: (!row.architecture.is_empty()).then(|| row.architecture.clone()),
            update_mechanism: if is_transitional {
                UpdateMechanism::Snapd
            } else {
                UpdateMechanism::Apt
            },
            health,
            confidence,
            is_default_command: false,
            diagnostics,
        }
    }

    fn query_origin(&self, package: &str, maintainer: &str) -> Option<String> {
        let spec = CommandSpec::new("apt-cache", ["policy", package]);
        let stdout = match self.runner.run(&spec) {
            Ok(out) if out.success() => out.stdout_lossy().into_owned(),
            _ => String::new(),
        };
        detect_origin_from_policy(&stdout, maintainer)
    }

    fn strip_test_root(&self, path: PathBuf) -> PathBuf {
        if self.fs_root == Path::new("/") {
            return path;
        }
        match path.strip_prefix(&self.fs_root) {
            Ok(rel) => PathBuf::from("/").join(rel),
            Err(_) => path,
        }
    }
}

impl PackageBackend for AptBackend {
    fn source_kind(&self) -> InstallSource {
        InstallSource::Apt
    }

    fn detect(&self) -> Result<BackendDetection, BackendError> {
        let mut owned_args = Vec::with_capacity(2 + DPKG_PATTERNS.len());
        owned_args.push("-W".to_owned());
        owned_args.push(format!("-f={DPKG_SHOWFORMAT}"));
        for pat in DPKG_PATTERNS {
            owned_args.push((*pat).to_owned());
        }
        let spec = CommandSpec::new("dpkg-query", owned_args);

        let output = match self.runner.run(&spec) {
            Ok(out) => out,
            Err(ExecError::NotFound { .. }) => {
                return Ok(BackendDetection::unavailable(
                    "apt.dpkg_query_missing",
                    "dpkg-query is not available on this system.",
                ));
            }
            Err(source) => {
                return Err(BackendError::Exec {
                    backend: BACKEND_NAME,
                    source,
                });
            }
        };

        // `dpkg-query` exits with 1 when some requested patterns are not installed,
        // while still printing structured lines for every matched package.
        let stdout = output.stdout_lossy();
        let rows = parse_dpkg_query_output(&stdout);

        let mut installations = Vec::new();
        let mut diagnostics = Vec::new();

        for row in rows {
            if row.is_installed() || row.is_broken_state() {
                installations.push(self.map_row(&row));
            }
        }

        if installations.is_empty() && !output.success() {
            let stderr = output.stderr_lossy();
            if !stderr.trim().is_empty() && !stderr.contains("no packages found") {
                diagnostics.push(DetectionDiagnostic::warning(
                    "apt.query_partial_error",
                    format!(
                        "dpkg-query exited with {:?}: {}",
                        output.status,
                        stderr.trim()
                    ),
                ));
            }
        }

        Ok(BackendDetection {
            installations,
            diagnostics,
            available: true,
        })
    }
}
