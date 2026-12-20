//! Integration tests for `onlyfox-detection` multi-source orchestration,
//! AppImage scanning, deduplication, and default-command resolution.

use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use onlyfox_core::{
    BackendDetection, BackendError, DetectionConfidence, FirefoxChannel, InstallSource,
    Installation, InstallationHealth, InstallationId, PackageBackend, PackageOwnership,
    UpdateMechanism,
};
use onlyfox_detection::{AppImageBackend, DetectionEngine};

struct StaticBackend {
    source: InstallSource,
    installs: Vec<Installation>,
}

impl PackageBackend for StaticBackend {
    fn source_kind(&self) -> InstallSource {
        self.source
    }

    fn detect(&self) -> Result<BackendDetection, BackendError> {
        Ok(BackendDetection {
            installations: self.installs.clone(),
            diagnostics: Vec::new(),
            available: true,
        })
    }
}

struct FailingBackend;

impl PackageBackend for FailingBackend {
    fn source_kind(&self) -> InstallSource {
        InstallSource::Snap
    }

    fn detect(&self) -> Result<BackendDetection, BackendError> {
        Err(BackendError::Unavailable {
            backend: "snap",
            reason: "simulated failure".to_owned(),
        })
    }
}

#[test]
fn appimage_detector_checks_elf_header_and_exec_bit_without_running()
-> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let good = tmp.path().join("Firefox-162.0.1-x86_64.AppImage");
    fs::write(&good, b"\x7fELFfake-appimage-bytes")?;
    #[cfg(unix)]
    fs::set_permissions(&good, fs::Permissions::from_mode(0o755))?;

    let bad = tmp.path().join("firefox-nightly-164.0a1-x86_64.AppImage");
    fs::write(&bad, b"not-an-elf-file")?;

    let backend = AppImageBackend::new(vec![
        tmp.path().to_path_buf(),
        tmp.path().join("missing-dir"),
    ]);
    let detection = backend.detect()?;
    assert!(detection.available);
    assert_eq!(detection.installations.len(), 2);

    let healthy = detection
        .installations
        .iter()
        .find(|i| i.channel == FirefoxChannel::Stable)
        .ok_or("missing stable appimage")?;
    assert_eq!(healthy.source, InstallSource::AppImage);
    assert_eq!(healthy.version.as_deref(), Some("162.0.1"));
    assert_eq!(healthy.architecture.as_deref(), Some("x86_64"));
    assert_eq!(healthy.health, InstallationHealth::Healthy);
    assert_eq!(healthy.confidence, DetectionConfidence::Medium);
    assert_eq!(healthy.ownership, PackageOwnership::UserManaged);

    let corrupt = detection
        .installations
        .iter()
        .find(|i| i.channel == FirefoxChannel::Nightly)
        .ok_or("missing nightly appimage")?;
    assert_eq!(corrupt.health, InstallationHealth::Broken);
    assert!(
        corrupt
            .diagnostics
            .iter()
            .any(|d| d.code == "appimage.invalid_header")
    );
    Ok(())
}

#[test]
fn engine_handles_multiple_sources_duplicates_failures_and_default_binary()
-> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let real_bin = tmp.path().join("firefox-bin");
    fs::write(&real_bin, b"bin")?;

    let apt_install = Installation {
        id: InstallationId("apt:firefox".to_owned()),
        version: Some("162.0.1".to_owned()),
        channel: FirefoxChannel::Stable,
        source: InstallSource::Apt,
        package_id: Some("firefox".to_owned()),
        executable_path: Some(real_bin.clone()),
        install_location: Some(PathBuf::from("/usr/lib/firefox")),
        ownership: PackageOwnership::PackageManager {
            manager: "dpkg/apt".to_owned(),
            origin: Some("packages.mozilla.org".to_owned()),
            scope: Some("system".to_owned()),
            transitional_to: None,
        },
        architecture: Some("amd64".to_owned()),
        update_mechanism: UpdateMechanism::Apt,
        health: InstallationHealth::Healthy,
        confidence: DetectionConfidence::High,
        is_default_command: false,
        diagnostics: Vec::new(),
    };

    let duplicate = apt_install.clone();
    let flatpak_install = Installation {
        id: InstallationId("flatpak:system:org.mozilla.firefox:stable".to_owned()),
        source: InstallSource::Flatpak,
        executable_path: Some(PathBuf::from(
            "/var/lib/flatpak/exports/bin/org.mozilla.firefox",
        )),
        ..apt_install.clone()
    };

    let engine = DetectionEngine::new(
        vec![
            Box::new(StaticBackend {
                source: InstallSource::Apt,
                installs: vec![apt_install, duplicate],
            }),
            Box::new(FailingBackend),
            Box::new(StaticBackend {
                source: InstallSource::Flatpak,
                installs: vec![flatpak_install],
            }),
        ],
        real_bin,
    );

    let report = engine.scan();
    assert_eq!(report.installations.len(), 2);
    assert!(report.installations[0].is_default_command);
    assert!(!report.installations[1].is_default_command);
    assert!(
        report
            .diagnostics
            .iter()
            .any(|d| d.code == "detection.duplicate_id")
    );
    assert!(
        report
            .diagnostics
            .iter()
            .any(|d| d.code == "detection.backend_failed")
    );
    assert!(
        report
            .diagnostics
            .iter()
            .any(|d| d.code == "detection.multiple_installations")
    );
    Ok(())
}

#[test]
fn live_default_linux_scan_is_read_only_and_succeeds() {
    let report = DetectionEngine::default_linux().scan();
    // Should always report status for all four configured sources.
    assert_eq!(report.sources.len(), 4);
    for inst in &report.installations {
        assert!(!inst.id.0.is_empty());
    }
}
