//! Read-only AppImage Firefox detector and independent policy contract.
//!
//! Scans configured directories (e.g., `~/Applications`, `~/.local/bin`, `/opt`)
//! without executing any discovered file. Verifies ELF magic bytes, checks
//! executable permissions, infers channel/version/architecture carefully from
//! filename metadata, and flags low/medium confidence honestly.

use std::fs::{self, File};
use std::io::Read;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use onlyfox_core::{
    BackendDetection, BackendError, DetectionConfidence, DetectionDiagnostic, FirefoxChannel,
    InstallSource, Installation, InstallationHealth, InstallationId, PackageBackend,
    PackageOwnership, SourcePolicyCapability, SourcePolicySupport, UpdateMechanism,
};

/// AppImage-specific update/policy mode (independent of APT, Snap, and Flatpak).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AppImageUpdatePolicy {
    /// User manually replaces the `.AppImage` file.
    ManualReplacement,
    /// Managed by an external AppImage integration tool (e.g., Gear Lever / AppImageUpdate).
    ExternalToolManaged,
}

/// Independent contract for AppImage management capabilities.
pub trait AppImageManagementBackend: Send + Sync {
    /// Report AppImage's independent policy capability.
    fn policy_capability(&self) -> SourcePolicyCapability {
        SourcePolicyCapability {
            source: InstallSource::AppImage,
            support: SourcePolicySupport::Unsupported,
            scope_note: "Standalone user-managed AppImages do not use system package-manager pinning.",
        }
    }

    /// Configured search directories for AppImage bundles.
    fn search_directories(&self) -> &[PathBuf];

    /// Effective update policy for user-managed AppImages.
    fn update_policy(&self) -> AppImageUpdatePolicy {
        AppImageUpdatePolicy::ManualReplacement
    }
}

/// ELF magic header (`\x7fELF`).
const ELF_MAGIC: &[u8; 4] = b"\x7fELF";

/// Read-only detector for Firefox `.AppImage` files across user and system directories.
pub struct AppImageBackend {
    search_dirs: Vec<PathBuf>,
}

impl AppImageBackend {
    /// Create an [`AppImageBackend`] scanning the given directories.
    pub fn new(search_dirs: Vec<PathBuf>) -> Self {
        Self { search_dirs }
    }

    /// Build default search directories for the current user (`$HOME`) and `/opt`.
    pub fn default_dirs(home_dir: Option<&Path>) -> Vec<PathBuf> {
        let mut dirs = Vec::new();
        if let Some(home) = home_dir {
            dirs.push(home.join("Applications"));
            dirs.push(home.join(".local/bin"));
            dirs.push(home.join("Downloads"));
        }
        dirs.push(PathBuf::from("/opt"));
        dirs
    }
}

impl PackageBackend for AppImageBackend {
    fn source_kind(&self) -> InstallSource {
        InstallSource::AppImage
    }

    fn detect(&self) -> Result<BackendDetection, BackendError> {
        let mut installations = Vec::new();
        let mut diagnostics = Vec::new();
        let mut any_dir_exists = false;

        for dir in &self.search_dirs {
            if !dir.exists() {
                continue;
            }
            any_dir_exists = true;

            let entries = match fs::read_dir(dir) {
                Ok(iter) => iter,
                Err(err) => {
                    diagnostics.push(DetectionDiagnostic::warning(
                        "appimage.dir_inaccessible",
                        format!("Could not read directory '{}': {err}", dir.display()),
                    ));
                    continue;
                }
            };

            for entry_res in entries {
                let entry = match entry_res {
                    Ok(e) => e,
                    Err(err) => {
                        diagnostics.push(DetectionDiagnostic::warning(
                            "appimage.entry_inaccessible",
                            format!("Could not inspect entry in '{}': {err}", dir.display()),
                        ));
                        continue;
                    }
                };

                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let Some(filename) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if !is_firefox_appimage_name(filename) {
                    continue;
                }

                installations.push(inspect_appimage(&path, filename));
            }
        }

        // Keep deterministic ordering across filesystems.
        installations.sort_by(|a, b| a.id.cmp(&b.id));

        Ok(BackendDetection {
            installations,
            diagnostics,
            available: any_dir_exists,
        })
    }
}

fn is_firefox_appimage_name(filename: &str) -> bool {
    let lower = filename.to_ascii_lowercase();
    lower.contains("firefox") && lower.ends_with(".appimage")
}

fn inspect_appimage(path: &Path, filename: &str) -> Installation {
    let mut diagnostics = Vec::new();

    let (is_elf, readable) = match File::open(path) {
        Ok(mut file) => {
            let mut header = [0u8; 4];
            match file.read_exact(&mut header) {
                Ok(()) => (&header == ELF_MAGIC, true),
                Err(_) => (false, true),
            }
        }
        Err(err) => {
            diagnostics.push(DetectionDiagnostic::warning(
                "appimage.unreadable",
                format!(
                    "Could not open '{}' to verify ELF header: {err}",
                    path.display()
                ),
            ));
            (false, false)
        }
    };

    let executable = is_executable(path);

    if readable && !is_elf {
        diagnostics.push(DetectionDiagnostic::error(
            "appimage.invalid_header",
            format!(
                "File '{}' does not start with a valid ELF header.",
                path.display()
            ),
        ));
    }
    if !executable {
        diagnostics.push(DetectionDiagnostic::warning(
            "appimage.not_executable",
            format!(
                "AppImage '{}' does not have the executable permission bit set.",
                path.display()
            ),
        ));
    }

    let version = extract_version_from_filename(filename);
    let architecture = extract_arch_from_filename(filename);
    let inferred = FirefoxChannel::infer(None, None, Some(filename), version.as_deref());
    let channel = if inferred == FirefoxChannel::Unknown
        && version
            .as_deref()
            .is_some_and(|v| v.chars().all(|c| c.is_ascii_digit() || c == '.'))
    {
        diagnostics.push(DetectionDiagnostic::info(
            "appimage.channel_inferred",
            "Channel inferred as Stable from plain release version in AppImage filename.",
        ));
        FirefoxChannel::Stable
    } else {
        inferred
    };

    if version.is_none() {
        diagnostics.push(DetectionDiagnostic::info(
            "appimage.version_unknown",
            "Version could not be determined from AppImage filename without executing it.",
        ));
    }

    let health = if !readable || !is_elf {
        InstallationHealth::Broken
    } else if !executable {
        InstallationHealth::Warning
    } else {
        InstallationHealth::Healthy
    };

    let confidence = if is_elf && version.is_some() {
        DetectionConfidence::Medium
    } else {
        DetectionConfidence::Low
    };

    // Stable deterministic ID derived from canonical/display path.
    let id_slug = format!("appimage:{}", stable_path_hash(path));

    Installation {
        id: InstallationId(id_slug),
        version,
        channel,
        source: InstallSource::AppImage,
        package_id: Some(filename.to_owned()),
        executable_path: Some(path.to_path_buf()),
        install_location: Some(path.to_path_buf()),
        ownership: PackageOwnership::UserManaged,
        architecture,
        update_mechanism: UpdateMechanism::ManualOrAppImageUpdater,
        health,
        confidence,
        is_default_command: false,
        diagnostics,
    }
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    fs::metadata(path)
        .map(|m| m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

fn extract_arch_from_filename(filename: &str) -> Option<String> {
    let lower = filename.to_ascii_lowercase();
    if lower.contains("x86_64") || lower.contains("amd64") {
        Some("x86_64".to_owned())
    } else if lower.contains("aarch64") || lower.contains("arm64") {
        Some("aarch64".to_owned())
    } else if lower.contains("i686") || lower.contains("i386") {
        Some("i686".to_owned())
    } else {
        None
    }
}

fn extract_version_from_filename(filename: &str) -> Option<String> {
    let stem = filename
        .strip_suffix(".AppImage")
        .or_else(|| filename.strip_suffix(".appimage"))
        .unwrap_or(filename);

    for token in stem.split(['-', '_']) {
        let mut chars = token.chars();
        if chars.next().is_some_and(|c| c.is_ascii_digit()) && token.contains('.') {
            return Some(token.to_owned());
        }
    }
    None
}

fn stable_path_hash(path: &Path) -> String {
    let bytes = path.to_string_lossy();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_metadata_from_appimage_filenames() {
        assert_eq!(
            extract_version_from_filename("Firefox-162.0.1-x86_64.AppImage").as_deref(),
            Some("162.0.1")
        );
        assert_eq!(
            extract_version_from_filename("firefox_nightly_164.0a1_aarch64.appimage").as_deref(),
            Some("164.0a1")
        );
        assert_eq!(
            extract_arch_from_filename("Firefox-162.0.1-x86_64.AppImage").as_deref(),
            Some("x86_64")
        );
        assert_eq!(
            extract_arch_from_filename("firefox-esr-140.2.0esr-arm64.AppImage").as_deref(),
            Some("aarch64")
        );
        assert!(is_firefox_appimage_name("Firefox-162.0.1.AppImage"));
        assert!(!is_firefox_appimage_name("Obsidian-1.15.1.AppImage"));
    }
}
