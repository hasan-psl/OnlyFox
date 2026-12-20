//! Mocked integration tests for `onlyfox-pkg-apt`.

use std::fs;
use std::sync::Arc;

use onlyfox_core::{
    CommandOutput, CommandSpec, DetectionConfidence, ExecError, FirefoxChannel, InstallSource,
    InstallationHealth, PackageBackend, PackageOwnership, ProcessRunner, UpdateMechanism,
};
use onlyfox_pkg_apt::AptBackend;

struct MockRunner {
    dpkg_result: Result<CommandOutput, ExecError>,
    policy_stdout: String,
}

impl ProcessRunner for MockRunner {
    fn run(&self, spec: &CommandSpec) -> Result<CommandOutput, ExecError> {
        let prog = spec.program.to_string_lossy();
        if prog == "dpkg-query" {
            match &self.dpkg_result {
                Ok(out) => Ok(out.clone()),
                Err(ExecError::NotFound { program }) => Err(ExecError::NotFound {
                    program: program.clone(),
                }),
                Err(_) => Err(ExecError::NotFound {
                    program: spec.program.clone(),
                }),
            }
        } else if prog == "apt-cache" {
            Ok(CommandOutput {
                status: Some(0),
                stdout: self.policy_stdout.as_bytes().to_vec(),
                stderr: Vec::new(),
            })
        } else {
            Err(ExecError::NotFound {
                program: spec.program.clone(),
            })
        }
    }
}

#[test]
fn detects_mozilla_apt_stable_and_nightly_separately() -> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    fs::create_dir_all(tmp.path().join("usr/lib/firefox"))?;
    fs::write(tmp.path().join("usr/lib/firefox/firefox"), b"ELF")?;
    fs::write(
        tmp.path().join("usr/lib/firefox/application.ini"),
        "[App]\nRemotingName=firefox\nVersion=162.0.1\nSourceRepository=https://hg.mozilla.org/releases/mozilla-release\n",
    )?;

    fs::create_dir_all(tmp.path().join("usr/lib/firefox-nightly"))?;
    fs::write(tmp.path().join("usr/lib/firefox-nightly/firefox"), b"ELF")?;
    fs::write(
        tmp.path().join("usr/lib/firefox-nightly/application.ini"),
        "[App]\nRemotingName=firefox-nightly\nVersion=164.0a1\nSourceRepository=https://hg.mozilla.org/mozilla-central\n",
    )?;

    let dpkg_stdout = "\
firefox\tii \t162.0.1~build1\tamd64\tMozilla Firefox\tlibgtk-3-0\n\
firefox-nightly\tii \t164.0a1~20261219\tamd64\tMozilla Firefox\tlibgtk-3-0\n\
firefox-esr\trc \t140.1.0esr\tamd64\tMozilla Firefox\tlibgtk-3-0\n";

    let policy_stdout = "\
firefox:
  Installed: 162.0.1~build1
  Version table:
 *** 162.0.1~build1 1000
        1000 https://packages.mozilla.org/apt mozilla/main amd64 Packages
        100 /var/lib/dpkg/status
";

    let runner = Arc::new(MockRunner {
        dpkg_result: Ok(CommandOutput {
            status: Some(1), // dpkg-query returns 1 when some patterns are absent
            stdout: dpkg_stdout.as_bytes().to_vec(),
            stderr: Vec::new(),
        }),
        policy_stdout: policy_stdout.to_owned(),
    });

    let backend = AptBackend::with_root(runner, tmp.path());
    let detection = backend.detect()?;
    assert!(detection.available);
    assert_eq!(detection.installations.len(), 2);

    let stable = &detection.installations[0];
    assert_eq!(stable.source, InstallSource::Apt);
    assert_eq!(stable.channel, FirefoxChannel::Stable);
    assert_eq!(stable.version.as_deref(), Some("162.0.1"));
    assert_eq!(stable.architecture.as_deref(), Some("amd64"));
    assert_eq!(stable.health, InstallationHealth::Healthy);
    assert_eq!(stable.confidence, DetectionConfidence::High);
    assert_eq!(stable.update_mechanism, UpdateMechanism::Apt);
    assert!(matches!(
        &stable.ownership,
        PackageOwnership::PackageManager { origin: Some(o), transitional_to: None, .. } if o == "packages.mozilla.org"
    ));

    let nightly = &detection.installations[1];
    assert_eq!(nightly.source, InstallSource::Apt); // NOT a separate package type!
    assert_eq!(nightly.channel, FirefoxChannel::Nightly);
    assert_eq!(nightly.package_id.as_deref(), Some("firefox-nightly"));
    assert_eq!(nightly.version.as_deref(), Some("164.0a1"));
    Ok(())
}

#[test]
fn detects_ubuntu_transitional_snap_wrapper_and_broken_state()
-> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    fs::create_dir_all(tmp.path().join("usr/bin"))?;
    fs::write(tmp.path().join("usr/bin/firefox"), b"#!/bin/sh\n")?;

    let dpkg_stdout = "\
firefox\tii \t1:1snap1-0ubuntu7\tamd64\tUbuntu Mozilla Team\tdebconf, snapd (>= 2.54)\n\
firefox-beta\tiU \t163.0b2\tamd64\tMozilla Firefox\tlibgtk-3-0\n";

    let runner = Arc::new(MockRunner {
        dpkg_result: Ok(CommandOutput {
            status: Some(0),
            stdout: dpkg_stdout.as_bytes().to_vec(),
            stderr: Vec::new(),
        }),
        policy_stdout: String::new(),
    });

    let backend = AptBackend::with_root(runner, tmp.path());
    let detection = backend.detect()?;
    assert_eq!(detection.installations.len(), 2);

    let wrapper = &detection.installations[0];
    assert_eq!(wrapper.health, InstallationHealth::Warning);
    assert_eq!(wrapper.update_mechanism, UpdateMechanism::Snapd);
    assert!(
        wrapper
            .diagnostics
            .iter()
            .any(|d| d.code == "apt.transitional_snap_wrapper")
    );
    assert!(matches!(
        &wrapper.ownership,
        PackageOwnership::PackageManager {
            transitional_to: Some(InstallSource::Snap),
            ..
        }
    ));

    let broken = &detection.installations[1];
    assert_eq!(broken.health, InstallationHealth::Broken);
    assert!(
        broken
            .diagnostics
            .iter()
            .any(|d| d.code == "apt.broken_package_state")
    );
    Ok(())
}

#[test]
fn handles_missing_dpkg_query_gracefully() -> Result<(), Box<dyn std::error::Error>> {
    let runner = Arc::new(MockRunner {
        dpkg_result: Err(ExecError::NotFound {
            program: "dpkg-query".into(),
        }),
        policy_stdout: String::new(),
    });
    let backend = AptBackend::new(runner);
    let detection = backend.detect()?;
    assert!(!detection.available);
    assert!(detection.installations.is_empty());
    Ok(())
}
