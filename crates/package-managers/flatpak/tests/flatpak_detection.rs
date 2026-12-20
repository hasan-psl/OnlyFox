//! Mocked tests for `onlyfox-pkg-flatpak`.

use std::path::PathBuf;
use std::sync::Arc;

use onlyfox_core::{
    CommandOutput, CommandSpec, DetectionConfidence, ExecError, FirefoxChannel, InstallSource,
    PackageBackend, PackageOwnership, ProcessRunner, UpdateMechanism,
};
use onlyfox_pkg_flatpak::FlatpakBackend;

struct MockFlatpak(Result<CommandOutput, ExecError>);

impl ProcessRunner for MockFlatpak {
    fn run(&self, spec: &CommandSpec) -> Result<CommandOutput, ExecError> {
        assert_eq!(spec.program.to_string_lossy(), "flatpak");
        match &self.0 {
            Ok(out) => Ok(out.clone()),
            Err(ExecError::NotFound { program }) => Err(ExecError::NotFound {
                program: program.clone(),
            }),
            Err(_) => Err(ExecError::NotFound {
                program: spec.program.clone(),
            }),
        }
    }
}

#[test]
fn detects_system_and_user_firefox_flatpaks_and_ignores_other_apps()
-> Result<(), Box<dyn std::error::Error>> {
    let stdout = "\
org.gnome.Epiphany\t51.3\tstable\tx86_64\tflathub\tsystem\n\
org.mozilla.firefox\t162.0.1\tstable\tx86_64\tflathub\tsystem\n\
org.mozilla.firefox\t163.0b2\tbeta\tx86_64\tflathub-beta\tuser\n";

    let backend = FlatpakBackend::with_home(
        Arc::new(MockFlatpak(Ok(CommandOutput {
            status: Some(0),
            stdout: stdout.as_bytes().to_vec(),
            stderr: Vec::new(),
        }))),
        Some(PathBuf::from("/home/alice")),
    );

    let detection = backend.detect()?;
    assert!(detection.available);
    assert_eq!(detection.installations.len(), 2);

    let sys = &detection.installations[0];
    assert_eq!(sys.source, InstallSource::Flatpak);
    assert_eq!(sys.channel, FirefoxChannel::Stable);
    assert_eq!(sys.version.as_deref(), Some("162.0.1"));
    assert_eq!(sys.architecture.as_deref(), Some("x86_64"));
    assert_eq!(sys.update_mechanism, UpdateMechanism::Flatpak);
    assert_eq!(sys.confidence, DetectionConfidence::High);
    assert!(matches!(
        &sys.ownership,
        PackageOwnership::PackageManager { origin: Some(o), scope: Some(s), .. }
            if o == "flathub" && s == "system"
    ));

    let beta_user = &detection.installations[1];
    assert_eq!(beta_user.source, InstallSource::Flatpak);
    assert_eq!(beta_user.channel, FirefoxChannel::Beta);
    assert_eq!(
        beta_user.executable_path,
        Some(PathBuf::from(
            "/home/alice/.local/share/flatpak/exports/bin/org.mozilla.firefox"
        ))
    );
    Ok(())
}

#[test]
fn handles_missing_flatpak_binary() -> Result<(), Box<dyn std::error::Error>> {
    let backend = FlatpakBackend::new(Arc::new(MockFlatpak(Err(ExecError::NotFound {
        program: "flatpak".into(),
    }))));
    let detection = backend.detect()?;
    assert!(!detection.available);
    assert!(detection.installations.is_empty());
    Ok(())
}
