//! Approved Mozilla APT repository, signing-key, preference, and package
//! management primitives used by `onlyfox-daemon`.
//!
//! # Security invariants
//! - All filesystem writes are restricted strictly to explicitly approved
//!   paths inside an injectable `fs_root` (`/` in production, temp dir in tests).
//! - Signing keys MUST match a trusted OpenPGP fingerprint in
//!   [`crate::keyring::MOZILLA_TRUSTED_FINGERPRINTS`] (fails closed if `gpg` is missing).
//! - Existing non-OnlyFox Mozilla repository configurations are NEVER silently replaced.
//! - Removing OnlyFox's repository removes ONLY `onlyfox-mozilla.sources`.
//! - No caller-supplied paths, repository URLs, arbitrary package names, or
//!   shell commands are accepted.
//! - Subprocess calls go through [`ProcessRunner`] with structured arguments.
//! - Writes are atomic (temp file + `sync_all` + `rename`) with backup snapshots
//!   under `/var/lib/onlyfox/backups`.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use onlyfox_core::{CommandSpec, ExecError, FirefoxChannel, ProcessRunner};

use crate::keyring::{
    DiscoveredKeyFile, KeyVerificationResult, MOZILLA_TRUSTED_FINGERPRINTS, discover_signing_keys,
    verify_key_bytes_with_runner, verify_key_file_with_runner,
};
use crate::policy::{AptPolicyStatus, inspect_apt_preferences};

/// Official Mozilla APT repository URI (fixed constant; never caller-supplied).
pub const MOZILLA_APT_URI: &str = "https://packages.mozilla.org/apt";

/// Official Mozilla APT suite name.
pub const MOZILLA_APT_SUITE: &str = "mozilla";

/// Official Mozilla APT component name.
pub const MOZILLA_APT_COMPONENT: &str = "main";

/// Approved managed deb822 repository file relative to `fs_root`.
pub const MANAGED_SOURCES_REL: &str = "etc/apt/sources.list.d/onlyfox-mozilla.sources";

/// Legacy/existing Mozilla deb822 repository file relative to `fs_root`.
pub const EXISTING_MOZILLA_SOURCES_REL: &str = "etc/apt/sources.list.d/mozilla.sources";

/// Approved Mozilla signing-key location relative to `fs_root`.
pub const MOZILLA_KEYRING_REL: &str = "etc/apt/keyrings/packages.mozilla.org.asc";

/// Approved managed APT preferences file relative to `fs_root`.
pub const MANAGED_PREFERENCES_REL: &str = "etc/apt/preferences.d/onlyfox-mozilla";

/// Approved backup directory for atomic rollback snapshots relative to `fs_root`.
pub const BACKUP_DIR_REL: &str = "var/lib/onlyfox/backups";

/// Approved APT package-source preference policy (APT packages only).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AptSourcePreference {
    /// Pin Mozilla APT packages at priority 1000 and block Ubuntu transitional `firefox`.
    PreferMozillaApt,
    /// Prefer distribution default priority (remove OnlyFox pin override).
    PreferDistroDefault,
    /// Remove OnlyFox pinning rules without forcing either source.
    NoPreference,
}

/// Approved APT package operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AptPackageAction {
    /// Install the channel's allow-listed Firefox package.
    Install,
    /// Upgrade/update the channel's allow-listed Firefox package.
    Update,
    /// Remove the channel's allow-listed Firefox package (never purges user profiles).
    Remove,
}

/// Repository file format discovered on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepoSourceFormat {
    /// Modern deb822 `.sources` format.
    Deb822,
    /// Legacy one-line `.list` format.
    LegacyList,
}

/// A discovered Mozilla APT repository configuration entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryConfigEntry {
    /// Display path relative to `/` (e.g., `"/etc/apt/sources.list.d/mozilla.sources"`).
    pub display_path: String,
    /// Format (`.sources` vs `.list`).
    pub format: RepoSourceFormat,
    /// Whether this file is managed by OnlyFox (`onlyfox-mozilla.sources`).
    pub managed_by_onlyfox: bool,
    /// Whether the entry appears enabled.
    pub enabled: bool,
    /// Declared `Signed-By` path, if present.
    pub signed_by: Option<String>,
}

/// Configuration conflict detected during repository inspection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryConflict {
    /// Stable conflict code.
    pub code: &'static str,
    /// Human-readable diagnostic explanation.
    pub message: String,
}

/// Remote reachability status for `https://packages.mozilla.org/apt`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepositoryAvailability {
    /// Remote Release metadata responded successfully over HTTPS.
    Available,
    /// Remote endpoint could not be reached or returned an error.
    Unreachable(String),
    /// Availability check was not performed or probe tool is unavailable.
    Unknown(String),
}

/// Structured outcome of verifying Mozilla APT repository configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryVerification {
    /// Whether a valid Mozilla APT source entry was found.
    pub repo_configured: bool,
    /// Primary active source file path (if detected).
    pub source_file: Option<String>,
    /// All discovered Mozilla APT source entries across `sources.list` and `sources.list.d`.
    pub discovered_sources: Vec<RepositoryConfigEntry>,
    /// All signing-key files discovered under `/etc/apt/keyrings` and `/etc/apt/trusted.gpg.d`.
    pub discovered_keys: Vec<DiscoveredKeyFile>,
    /// Whether the Mozilla signing key file is present and fingerprint-verified.
    pub signing_key_valid: bool,
    /// Key file path (if present).
    pub signing_key_path: Option<String>,
    /// Detailed OpenPGP fingerprint verification outcome.
    pub key_verification: Option<KeyVerificationResult>,
    /// Whether an APT pinning preference file for Mozilla is present.
    pub preference_configured: bool,
    /// Active preferences file path (if detected).
    pub preference_file: Option<String>,
    /// Detailed APT preference rules and conflicts.
    pub policy_status: AptPolicyStatus,
    /// Detected repository/pinning/key conflicts.
    pub conflicts: Vec<RepositoryConflict>,
    /// Remote availability check result.
    pub availability: RepositoryAvailability,
    /// Human-readable diagnostic notes.
    pub notes: Vec<String>,
}

/// Structured result of a single approved system operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AptOpReport {
    /// Short operation label.
    pub operation: &'static str,
    /// Whether the operation succeeded.
    pub succeeded: bool,
    /// Concise summary safe to return over D-Bus.
    pub summary: String,
    /// Paths touched (if any).
    pub touched_paths: Vec<String>,
}

/// Map an approved [`FirefoxChannel`] to its exact allow-listed Debian package name.
///
/// Returns `None` for [`FirefoxChannel::Unknown`], preventing unvalidated names
/// from ever reaching `apt-get`.
pub fn allowlisted_package_for_channel(channel: FirefoxChannel) -> Option<&'static str> {
    match channel {
        FirefoxChannel::Stable => Some("firefox"),
        FirefoxChannel::Esr => Some("firefox-esr"),
        FirefoxChannel::Beta => Some("firefox-beta"),
        FirefoxChannel::Nightly => Some("firefox-nightly"),
        FirefoxChannel::Unknown => None,
    }
}

/// Allow-listed CPU architecture string for deb822 `Architectures:` field.
pub fn validate_architecture(arch: &str) -> Result<&str, String> {
    match arch.trim() {
        "amd64" => Ok("amd64"),
        "arm64" => Ok("arm64"),
        "i386" => Ok("i386"),
        other => Err(format!(
            "unsupported architecture '{other}' (allowed: amd64, arm64, i386)"
        )),
    }
}

/// Render the approved official Mozilla APT deb822 `.sources` file content.
pub fn render_mozilla_sources(arch: &str) -> Result<String, String> {
    let valid_arch = validate_architecture(arch)?;
    Ok(format!(
        "# Managed by OnlyFox (approved Mozilla APT repository)\n\
Types: deb\n\
URIs: {MOZILLA_APT_URI}\n\
Suites: {MOZILLA_APT_SUITE}\n\
Components: {MOZILLA_APT_COMPONENT}\n\
Architectures: {valid_arch}\n\
Signed-By: /{MOZILLA_KEYRING_REL}\n\
Enabled: yes\n"
    ))
}

/// Render the approved APT preferences file content for `preference`.
pub fn render_apt_preferences(preference: AptSourcePreference) -> Option<String> {
    match preference {
        AptSourcePreference::PreferMozillaApt => Some(
            "# Managed by OnlyFox (Mozilla APT priority policy — APT packages only)\n\
Package: firefox firefox-esr firefox-beta firefox-nightly\n\
Pin: origin \"packages.mozilla.org\"\n\
Pin-Priority: 1000\n\
\n\
Package: firefox\n\
Pin: release o=Ubuntu\n\
Pin-Priority: -1\n"
                .to_owned(),
        ),
        AptSourcePreference::PreferDistroDefault | AptSourcePreference::NoPreference => None,
    }
}

/// Discover all Mozilla APT repository entries in `etc/apt/sources.list` and
/// `etc/apt/sources.list.d/` (`*.sources` and `*.list`).
pub fn discover_mozilla_sources(fs_root: &Path) -> Vec<RepositoryConfigEntry> {
    let mut found = Vec::new();

    let single = fs_root.join("etc/apt/sources.list");
    if single.is_file()
        && let Ok(content) = fs::read_to_string(&single)
        && let Some(entry) = parse_legacy_list_entry("/etc/apt/sources.list", &content)
    {
        found.push(entry);
    }

    let dir = fs_root.join("etc/apt/sources.list.d");
    let Ok(entries) = fs::read_dir(&dir) else {
        return found;
    };

    let mut paths = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() {
            paths.push(p);
        }
    }
    paths.sort();

    for path in paths {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let display = format!("/etc/apt/sources.list.d/{name}");
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };

        if name.ends_with(".sources") {
            if let Some(entry) = parse_deb822_entry(&display, &content) {
                found.push(entry);
            }
        } else if name.ends_with(".list")
            && let Some(entry) = parse_legacy_list_entry(&display, &content)
        {
            found.push(entry);
        }
    }

    found
}

fn parse_deb822_entry(display_path: &str, content: &str) -> Option<RepositoryConfigEntry> {
    if !content.contains(MOZILLA_APT_URI) {
        return None;
    }
    let mut enabled = true;
    let mut signed_by = None;

    for raw in content.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            match k.trim().to_ascii_lowercase().as_str() {
                "enabled" => {
                    let val = v.trim().to_ascii_lowercase();
                    enabled = !matches!(val.as_str(), "no" | "false" | "0");
                }
                "signed-by" => {
                    let val = v.trim();
                    if !val.is_empty() {
                        signed_by = Some(val.to_owned());
                    }
                }
                _ => {}
            }
        }
    }

    Some(RepositoryConfigEntry {
        display_path: display_path.to_owned(),
        format: RepoSourceFormat::Deb822,
        managed_by_onlyfox: display_path == format!("/{MANAGED_SOURCES_REL}"),
        enabled,
        signed_by,
    })
}

fn parse_legacy_list_entry(display_path: &str, content: &str) -> Option<RepositoryConfigEntry> {
    let mut matched = false;
    let mut enabled = false;
    let mut signed_by = None;

    for raw in content.lines() {
        let line = raw.trim();
        if !line.contains(MOZILLA_APT_URI) {
            continue;
        }
        matched = true;
        if !line.starts_with('#') {
            enabled = true;
        }
        if let Some(start) = line.find("signed-by=") {
            let rest = &line[start + "signed-by=".len()..];
            let end = rest.find([']', ' ', '\t']).unwrap_or(rest.len());
            let val = rest[..end].trim();
            if !val.is_empty() {
                signed_by = Some(val.to_owned());
            }
        }
    }

    matched.then(|| RepositoryConfigEntry {
        display_path: display_path.to_owned(),
        format: RepoSourceFormat::LegacyList,
        managed_by_onlyfox: false,
        enabled,
        signed_by,
    })
}

/// Check remote reachability of the official Mozilla APT repository over HTTPS only.
pub fn check_repository_availability(runner: &dyn ProcessRunner) -> RepositoryAvailability {
    let release_url = format!("{MOZILLA_APT_URI}/dists/{MOZILLA_APT_SUITE}/Release");
    let spec = CommandSpec::new(
        "curl",
        [
            "--silent",
            "--show-error",
            "--head",
            "--fail",
            "--max-time",
            "5",
            "--proto",
            "=https",
            &release_url,
        ],
    );

    match runner.run(&spec) {
        Ok(out) if out.success() => RepositoryAvailability::Available,
        Ok(out) => {
            let detail = out.stderr_lossy();
            let trimmed = detail.trim();
            RepositoryAvailability::Unreachable(if trimmed.is_empty() {
                format!("HTTP probe exited with {:?}", out.status)
            } else {
                trimmed.to_owned()
            })
        }
        Err(ExecError::NotFound { .. }) => {
            RepositoryAvailability::Unknown("curl is not available for HTTPS probe".to_owned())
        }
        Err(err) => RepositoryAvailability::Unreachable(err.to_string()),
    }
}

/// Privileged APT manager scoped strictly to approved paths inside `fs_root`.
pub struct AptRepositoryManager {
    runner: Arc<dyn ProcessRunner>,
    fs_root: PathBuf,
}

impl AptRepositoryManager {
    /// Create a manager targeting the real host filesystem (`/`).
    pub fn new(runner: Arc<dyn ProcessRunner>) -> Self {
        Self {
            runner,
            fs_root: PathBuf::from("/"),
        }
    }

    /// Create a manager rooted at `fs_root` (for deterministic tests without root).
    pub fn with_root(runner: Arc<dyn ProcessRunner>, fs_root: impl Into<PathBuf>) -> Self {
        Self {
            runner,
            fs_root: fs_root.into(),
        }
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.fs_root.join(rel)
    }

    /// Verify existing Mozilla APT repository, signing key fingerprint, pinning
    /// conflicts, and optional remote availability read-only.
    pub fn verify_repository(&self) -> RepositoryVerification {
        self.verify_repository_with_availability(false)
    }

    /// Full verification optionally performing an HTTPS availability probe.
    pub fn verify_repository_with_availability(
        &self,
        check_remote: bool,
    ) -> RepositoryVerification {
        let mut notes = Vec::new();
        let mut conflicts = Vec::new();

        let discovered_sources = discover_mozilla_sources(&self.fs_root);
        let enabled_sources: Vec<&RepositoryConfigEntry> =
            discovered_sources.iter().filter(|s| s.enabled).collect();
        let repo_configured = !enabled_sources.is_empty();
        let source_file = enabled_sources
            .first()
            .copied()
            .or_else(|| discovered_sources.first())
            .map(|s| s.display_path.clone());

        if enabled_sources.len() > 1 {
            let paths: Vec<&str> = enabled_sources
                .iter()
                .map(|s| s.display_path.as_str())
                .collect();
            conflicts.push(RepositoryConflict {
                code: "apt.duplicate_mozilla_sources",
                message: format!(
                    "Multiple enabled Mozilla APT source files found: {}",
                    paths.join(", ")
                ),
            });
        }

        for src in &discovered_sources {
            if !src.enabled {
                conflicts.push(RepositoryConflict {
                    code: "apt.disabled_mozilla_source",
                    message: format!("Mozilla APT source '{}' is disabled.", src.display_path),
                });
            }
            if src.format == RepoSourceFormat::LegacyList {
                conflicts.push(RepositoryConflict {
                    code: "apt.legacy_list_format",
                    message: format!(
                        "Mozilla APT source '{}' uses legacy .list format instead of deb822 .sources.",
                        src.display_path
                    ),
                });
            }
            if let Some(sb) = &src.signed_by
                && sb != &format!("/{MOZILLA_KEYRING_REL}")
            {
                conflicts.push(RepositoryConflict {
                    code: "apt.signing_key_path_mismatch",
                    message: format!(
                        "Source '{}' references Signed-By '{}', expected '/{MOZILLA_KEYRING_REL}'.",
                        src.display_path, sb
                    ),
                });
            }
        }

        let discovered_keys = discover_signing_keys(&self.fs_root);
        let keyring_path = self.path(MOZILLA_KEYRING_REL);
        let (signing_key_valid, signing_key_path, key_verification) = if keyring_path.is_file() {
            let verified = verify_key_file_with_runner(
                self.runner.as_ref(),
                &keyring_path,
                &format!("/{MOZILLA_KEYRING_REL}"),
                MOZILLA_TRUSTED_FINGERPRINTS,
            );
            for diag in &verified.diagnostics {
                notes.push(diag.clone());
            }
            (
                verified.trusted,
                Some(format!("/{MOZILLA_KEYRING_REL}")),
                Some(verified),
            )
        } else {
            notes.push(format!("Signing key '/{MOZILLA_KEYRING_REL}' is missing."));
            (false, None, None)
        };

        let policy_status = inspect_apt_preferences(&self.fs_root);
        for msg in &policy_status.conflicts {
            conflicts.push(RepositoryConflict {
                code: "apt.conflicting_pin_rules",
                message: msg.clone(),
            });
        }

        let preference_file = [
            MANAGED_PREFERENCES_REL,
            "etc/apt/preferences.d/mozilla-firefox",
            "etc/apt/preferences.d/mozilla",
        ]
        .into_iter()
        .find(|rel| self.path(rel).is_file())
        .map(|rel| format!("/{rel}"));

        let availability = if check_remote {
            check_repository_availability(self.runner.as_ref())
        } else {
            RepositoryAvailability::Unknown("remote availability check not requested".to_owned())
        };

        RepositoryVerification {
            repo_configured,
            source_file,
            discovered_sources,
            discovered_keys,
            signing_key_valid,
            signing_key_path,
            key_verification,
            preference_configured: preference_file.is_some(),
            preference_file,
            policy_status,
            conflicts,
            availability,
            notes,
        }
    }

    /// Atomically install or update the approved OnlyFox Mozilla APT `.sources` file.
    ///
    /// **Safety invariant:** Refuses to silently duplicate or replace an existing
    /// external (non-OnlyFox) Mozilla repository configuration file.
    pub fn add_mozilla_repository(&self, arch: &str) -> Result<AptOpReport, String> {
        let content = render_mozilla_sources(arch)?;

        let existing = discover_mozilla_sources(&self.fs_root);
        let external: Vec<&str> = existing
            .iter()
            .filter(|e| !e.managed_by_onlyfox)
            .map(|e| e.display_path.as_str())
            .collect();
        if !external.is_empty() {
            return Err(format!(
                "refusing to create '/{MANAGED_SOURCES_REL}' because an existing Mozilla APT configuration was found: {}; review or remove it explicitly first",
                external.join(", ")
            ));
        }

        let target = self.path(MANAGED_SOURCES_REL);
        self.backup_if_exists(&target, "onlyfox-mozilla.sources")?;
        atomic_write(&target, content.as_bytes())?;

        Ok(AptOpReport {
            operation: "add_mozilla_repository",
            succeeded: true,
            summary: format!("Configured approved Mozilla APT repository for {arch}."),
            touched_paths: vec![format!("/{MANAGED_SOURCES_REL}")],
        })
    }

    /// Remove ONLY the OnlyFox-managed Mozilla APT `.sources` file (with backup snapshot).
    pub fn remove_mozilla_repository(&self) -> Result<AptOpReport, String> {
        let target = self.path(MANAGED_SOURCES_REL);
        if !target.exists() {
            return Ok(AptOpReport {
                operation: "remove_mozilla_repository",
                succeeded: true,
                summary: "No OnlyFox-managed Mozilla repository file was present.".to_owned(),
                touched_paths: Vec::new(),
            });
        }
        self.backup_if_exists(&target, "onlyfox-mozilla.sources")?;
        fs::remove_file(&target)
            .map_err(|e| format!("failed to remove '{}': {e}", target.display()))?;

        Ok(AptOpReport {
            operation: "remove_mozilla_repository",
            succeeded: true,
            summary: "Removed OnlyFox-managed Mozilla APT repository configuration.".to_owned(),
            touched_paths: vec![format!("/{MANAGED_SOURCES_REL}")],
        })
    }

    /// Verify OpenPGP fingerprint against [`MOZILLA_TRUSTED_FINGERPRINTS`] and
    /// atomically install the approved Mozilla signing key.
    ///
    /// Fails closed if `gpg` is unavailable, or if the key is untrusted, expired, or revoked.
    pub fn install_signing_key(&self, armored_key: &[u8]) -> Result<AptOpReport, String> {
        verify_key_bytes_with_runner(
            self.runner.as_ref(),
            armored_key,
            MOZILLA_TRUSTED_FINGERPRINTS,
        )?;
        let target = self.path(MOZILLA_KEYRING_REL);
        self.backup_if_exists(&target, "packages.mozilla.org.asc")?;
        atomic_write(&target, armored_key)?;

        Ok(AptOpReport {
            operation: "install_signing_key",
            succeeded: true,
            summary: "Verified trusted Mozilla fingerprint and installed signing key.".to_owned(),
            touched_paths: vec![format!("/{MOZILLA_KEYRING_REL}")],
        })
    }

    /// Remove the Mozilla signing key file (with backup snapshot).
    pub fn remove_signing_key(&self) -> Result<AptOpReport, String> {
        let target = self.path(MOZILLA_KEYRING_REL);
        if !target.exists() {
            return Ok(AptOpReport {
                operation: "remove_signing_key",
                succeeded: true,
                summary: "Mozilla signing key file was not present.".to_owned(),
                touched_paths: Vec::new(),
            });
        }
        self.backup_if_exists(&target, "packages.mozilla.org.asc")?;
        fs::remove_file(&target)
            .map_err(|e| format!("failed to remove '{}': {e}", target.display()))?;

        Ok(AptOpReport {
            operation: "remove_signing_key",
            succeeded: true,
            summary: "Removed Mozilla signing key.".to_owned(),
            touched_paths: vec![format!("/{MOZILLA_KEYRING_REL}")],
        })
    }

    /// Apply or remove the OnlyFox-managed APT preferences file (APT packages only).
    pub fn apply_preferences(
        &self,
        preference: AptSourcePreference,
    ) -> Result<AptOpReport, String> {
        let target = self.path(MANAGED_PREFERENCES_REL);
        match render_apt_preferences(preference) {
            Some(content) => {
                self.backup_if_exists(&target, "onlyfox-mozilla.pref")?;
                atomic_write(&target, content.as_bytes())?;
                Ok(AptOpReport {
                    operation: "apply_preferences",
                    succeeded: true,
                    summary: "Applied Mozilla APT priority preferences (APT packages only)."
                        .to_owned(),
                    touched_paths: vec![format!("/{MANAGED_PREFERENCES_REL}")],
                })
            }
            None => {
                if !target.exists() {
                    return Ok(AptOpReport {
                        operation: "apply_preferences",
                        succeeded: true,
                        summary: "No OnlyFox-managed APT preferences file to remove.".to_owned(),
                        touched_paths: Vec::new(),
                    });
                }
                self.backup_if_exists(&target, "onlyfox-mozilla.pref")?;
                fs::remove_file(&target)
                    .map_err(|e| format!("failed to remove '{}': {e}", target.display()))?;
                Ok(AptOpReport {
                    operation: "apply_preferences",
                    succeeded: true,
                    summary: "Removed OnlyFox-managed APT preferences override.".to_owned(),
                    touched_paths: vec![format!("/{MANAGED_PREFERENCES_REL}")],
                })
            }
        }
    }

    /// Execute an approved, allow-listed `apt-get` operation for a Firefox channel.
    ///
    /// Never removes competing Snap, Flatpak, or AppImage installations.
    pub fn run_package_action(
        &self,
        action: AptPackageAction,
        channel: FirefoxChannel,
    ) -> Result<AptOpReport, String> {
        let package = allowlisted_package_for_channel(channel)
            .ok_or_else(|| "cannot perform APT operation on unknown Firefox channel".to_owned())?;

        let (op_label, args): (&'static str, Vec<&str>) = match action {
            AptPackageAction::Install => ("install_firefox", vec!["-y", "install", "--", package]),
            AptPackageAction::Update => (
                "update_firefox",
                vec!["-y", "install", "--only-upgrade", "--", package],
            ),
            AptPackageAction::Remove => ("remove_firefox", vec!["-y", "remove", "--", package]),
        };

        let mut spec = CommandSpec::new("/usr/bin/apt-get", args);
        spec.env
            .push(("DEBIAN_FRONTEND".into(), "noninteractive".into()));

        let out = self
            .runner
            .run(&spec)
            .map_err(|e| format!("failed to invoke apt-get: {e}"))?;

        if out.success() {
            Ok(AptOpReport {
                operation: op_label,
                succeeded: true,
                summary: format!("{op_label} completed for package '{package}'."),
                touched_paths: Vec::new(),
            })
        } else {
            let stderr = out.stderr_lossy();
            let detail = stderr.trim();
            Err(format!(
                "apt-get failed with exit {:?}: {}",
                out.status,
                if detail.is_empty() {
                    "no error details"
                } else {
                    detail
                }
            ))
        }
    }

    fn backup_if_exists(&self, target: &Path, label: &str) -> Result<(), String> {
        if !target.is_file() {
            return Ok(());
        }
        let backup_dir = self.path(BACKUP_DIR_REL);
        fs::create_dir_all(&backup_dir).map_err(|e| {
            format!(
                "failed to create backup directory '{}': {e}",
                backup_dir.display()
            )
        })?;
        let backup_path = backup_dir.join(format!("{label}.bak"));
        fs::copy(target, &backup_path).map_err(|e| {
            format!(
                "failed to back up '{}' to '{}': {e}",
                target.display(),
                backup_path.display()
            )
        })?;
        Ok(())
    }
}

fn atomic_write(target: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create directory '{}': {e}", parent.display()))?;
    }
    let tmp = target.with_extension("onlyfox.tmp");
    {
        let mut f = File::create(&tmp)
            .map_err(|e| format!("failed to create temp file '{}': {e}", tmp.display()))?;
        f.write_all(bytes)
            .map_err(|e| format!("failed to write temp file '{}': {e}", tmp.display()))?;
        f.sync_all()
            .map_err(|e| format!("failed to sync temp file '{}': {e}", tmp.display()))?;
    }
    fs::rename(&tmp, target)
        .map_err(|e| format!("failed to replace '{}': {e}", target.display()))?;
    Ok(())
}
