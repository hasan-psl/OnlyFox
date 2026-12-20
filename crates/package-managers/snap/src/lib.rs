//! Read-only Snap Firefox installation detector.
//!
//! Prefers structured files (`/snap/firefox/current/meta/snap.yaml` and
//! `application.ini`) over localized CLI output so detection works reliably
//! without root privileges or locale sensitivity. Zero system mutations.

pub mod management;

pub use management::{SnapManagementBackend, SnapPolicyStatus, SnapRiskLevel};

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use onlyfox_core::{
    ApplicationIni, BackendDetection, BackendError, DetectionConfidence, DetectionDiagnostic,
    FirefoxChannel, InstallSource, Installation, InstallationHealth, InstallationId,
    PackageBackend, PackageOwnership, UpdateMechanism,
};

/// Minimal structured fields extracted from `meta/snap.yaml`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SnapYamlMetadata {
    /// Snap package name.
    pub name: Option<String>,
    /// Upstream/snap version string.
    pub version: Option<String>,
    /// Declared architectures.
    pub architectures: Vec<String>,
    /// Snap grade (`stable`, `devel`).
    pub grade: Option<String>,
    /// Confinement (`strict`, `classic`).
    pub confinement: Option<String>,
}

/// Parse top-level scalar fields and `architectures` list from `meta/snap.yaml`.
pub fn parse_snap_yaml(content: &str) -> SnapYamlMetadata {
    let mut meta = SnapYamlMetadata::default();
    let mut in_architectures = false;

    for raw in content.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        let is_indented = raw.starts_with(' ') || raw.starts_with('\t');
        if in_architectures && is_indented {
            if let Some(item) = trimmed.strip_prefix('-') {
                let arch = item.trim().trim_matches('"').trim_matches('\'');
                if !arch.is_empty() {
                    meta.architectures.push(arch.to_owned());
                }
            }
            continue;
        }
        in_architectures = false;

        if is_indented {
            continue;
        }

        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim();
            let val = v.trim().trim_matches('"').trim_matches('\'');
            match key {
                "name" if !val.is_empty() => meta.name = Some(val.to_owned()),
                "version" if !val.is_empty() => meta.version = Some(val.to_owned()),
                "grade" if !val.is_empty() => meta.grade = Some(val.to_owned()),
                "confinement" if !val.is_empty() => meta.confinement = Some(val.to_owned()),
                "architectures" => {
                    if val.starts_with('[') && val.ends_with(']') {
                        for item in val[1..val.len() - 1].split(',') {
                            let arch = item.trim().trim_matches('"').trim_matches('\'');
                            if !arch.is_empty() {
                                meta.architectures.push(arch.to_owned());
                            }
                        }
                    } else {
                        in_architectures = true;
                    }
                }
                _ => {}
            }
        }
    }

    meta
}

/// Read-only Snap detector inspecting `/snap/firefox` (or a test root).
pub struct SnapBackend {
    fs_root: PathBuf,
}

impl Default for SnapBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl SnapBackend {
    /// Create a [`SnapBackend`] inspecting the real host (`/`).
    pub fn new() -> Self {
        Self {
            fs_root: PathBuf::from("/"),
        }
    }

    /// Create a [`SnapBackend`] rooted at `fs_root` (for deterministic tests).
    pub fn with_root(fs_root: impl Into<PathBuf>) -> Self {
        Self {
            fs_root: fs_root.into(),
        }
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

    fn read_snap_manifest_hint(&self, snap_dir: &Path) -> BTreeMap<String, String> {
        let mut hints = BTreeMap::new();
        let manifest_yaml = snap_dir.join("current/meta/snap.yaml");
        if let Ok(content) = fs::read_to_string(&manifest_yaml) {
            let parsed = parse_snap_yaml(&content);
            if let Some(name) = parsed.name {
                hints.insert("name".to_owned(), name);
            }
            if let Some(version) = parsed.version {
                hints.insert("version".to_owned(), version);
            }
            if let Some(arch) = parsed.architectures.into_iter().next() {
                hints.insert("arch".to_owned(), arch);
            }
            if let Some(grade) = parsed.grade {
                hints.insert("grade".to_owned(), grade);
            }
        }
        hints
    }
}

impl PackageBackend for SnapBackend {
    fn source_kind(&self) -> InstallSource {
        InstallSource::Snap
    }

    fn detect(&self) -> Result<BackendDetection, BackendError> {
        let snap_root = self.fs_root.join("snap");
        let snap_dir = snap_root.join("firefox");
        let available = snap_root.is_dir() || self.fs_root.join("usr/bin/snap").exists();

        if !available {
            return Ok(BackendDetection::unavailable(
                "snap.unavailable",
                "Snap does not appear to be installed on this system.",
            ));
        }

        if !snap_dir.exists() {
            return Ok(BackendDetection {
                installations: Vec::new(),
                diagnostics: Vec::new(),
                available: true,
            });
        }

        let mut diagnostics = Vec::new();
        let current_dir = snap_dir.join("current");
        let wrapper_bin = snap_root.join("bin/firefox");
        let inner_bin = current_dir.join("usr/lib/firefox/firefox");
        let ini_path = current_dir.join("usr/lib/firefox/application.ini");

        let snap_meta = self.read_snap_manifest_hint(&snap_dir);
        let ini = fs::read_to_string(&ini_path)
            .ok()
            .map(|content| ApplicationIni::parse(&content));

        let package_id = snap_meta
            .get("name")
            .cloned()
            .unwrap_or_else(|| "firefox".to_owned());

        let version = ini
            .as_ref()
            .and_then(|i| i.version.clone())
            .or_else(|| snap_meta.get("version").cloned());

        let architecture = snap_meta.get("arch").cloned();

        let channel = FirefoxChannel::infer(
            ini.as_ref().and_then(|i| i.source_repository.as_deref()),
            ini.as_ref().and_then(|i| i.remoting_name.as_deref()),
            Some(&package_id),
            version.as_deref(),
        );

        let executable_path = if wrapper_bin.exists() {
            Some(self.strip_test_root(wrapper_bin))
        } else if inner_bin.exists() {
            Some(self.strip_test_root(inner_bin))
        } else {
            diagnostics.push(DetectionDiagnostic::warning(
                "snap.executable_missing",
                "Snap directory '/snap/firefox' exists, but executable was not found.",
            ));
            None
        };

        let confidence = if !snap_meta.is_empty() && ini.is_some() {
            DetectionConfidence::High
        } else if !snap_meta.is_empty() || ini.is_some() {
            diagnostics.push(DetectionDiagnostic::info(
                "snap.partial_metadata",
                "Some Snap Firefox metadata files were missing or unreadable.",
            ));
            DetectionConfidence::Medium
        } else {
            diagnostics.push(DetectionDiagnostic::warning(
                "snap.metadata_inaccessible",
                "Found '/snap/firefox' but could not read snap.yaml or application.ini.",
            ));
            DetectionConfidence::Low
        };

        let health = if executable_path.is_some() {
            InstallationHealth::Healthy
        } else {
            InstallationHealth::Broken
        };

        let installation = Installation {
            id: InstallationId(format!("snap:{package_id}")),
            version,
            channel,
            source: InstallSource::Snap,
            package_id: Some(package_id),
            executable_path,
            install_location: Some(self.strip_test_root(current_dir)),
            ownership: PackageOwnership::PackageManager {
                manager: "snapd".to_owned(),
                origin: Some("snapcraft".to_owned()),
                scope: Some("system".to_owned()),
                transitional_to: None,
            },
            architecture,
            update_mechanism: UpdateMechanism::Snapd,
            health,
            confidence,
            is_default_command: false,
            diagnostics,
        };

        Ok(BackendDetection {
            installations: vec![installation],
            diagnostics: Vec::new(),
            available: true,
        })
    }
}
