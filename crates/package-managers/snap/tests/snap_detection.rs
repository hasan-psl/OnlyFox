//! Mocked filesystem tests for `onlyfox-pkg-snap`.

use std::fs;

use onlyfox_core::{
    DetectionConfidence, FirefoxChannel, InstallSource, InstallationHealth, PackageBackend,
    UpdateMechanism,
};
use onlyfox_pkg_snap::SnapBackend;

#[test]
fn detects_healthy_snap_with_structured_metadata() -> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let snap_cur = tmp.path().join("snap/firefox/current");
    fs::create_dir_all(snap_cur.join("meta"))?;
    fs::create_dir_all(snap_cur.join("usr/lib/firefox"))?;
    fs::create_dir_all(tmp.path().join("snap/bin"))?;

    fs::write(tmp.path().join("snap/bin/firefox"), b"wrapper")?;
    fs::write(
        snap_cur.join("meta/snap.yaml"),
        "name: firefox\nversion: 162.0.1-1\ngrade: stable\nconfinement: strict\narchitectures:\n  - amd64\n",
    )?;
    fs::write(
        snap_cur.join("usr/lib/firefox/application.ini"),
        "[App]\nRemotingName=firefox\nVersion=162.0.1\nSourceRepository=https://hg.mozilla.org/releases/mozilla-release\n",
    )?;

    let backend = SnapBackend::with_root(tmp.path());
    let detection = backend.detect()?;
    assert!(detection.available);
    assert_eq!(detection.installations.len(), 1);

    let inst = &detection.installations[0];
    assert_eq!(inst.source, InstallSource::Snap);
    assert_eq!(inst.channel, FirefoxChannel::Stable);
    assert_eq!(inst.version.as_deref(), Some("162.0.1"));
    assert_eq!(inst.architecture.as_deref(), Some("amd64"));
    assert_eq!(inst.update_mechanism, UpdateMechanism::Snapd);
    assert_eq!(inst.health, InstallationHealth::Healthy);
    assert_eq!(inst.confidence, DetectionConfidence::High);
    Ok(())
}

#[test]
fn reports_low_confidence_and_broken_when_metadata_and_bin_missing()
-> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    fs::create_dir_all(tmp.path().join("snap/firefox/current"))?;

    let backend = SnapBackend::with_root(tmp.path());
    let detection = backend.detect()?;
    assert!(detection.available);
    assert_eq!(detection.installations.len(), 1);

    let inst = &detection.installations[0];
    assert_eq!(inst.health, InstallationHealth::Broken);
    assert_eq!(inst.confidence, DetectionConfidence::Low);
    assert!(
        inst.diagnostics
            .iter()
            .any(|d| d.code == "snap.executable_missing")
    );
    Ok(())
}

#[test]
fn unavailable_when_snap_absent() -> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let backend = SnapBackend::with_root(tmp.path());
    let detection = backend.detect()?;
    assert!(!detection.available);
    assert!(detection.installations.is_empty());
    Ok(())
}
